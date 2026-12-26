//! Starting, watching and restarting driver processes (SDD 4.4), and their link sessions.

use crate::router::Input;
use crate::log::log;
use crate::verbosity;
use futures_util::{SinkExt, StreamExt};
use quantum_link::{DriverMsg, ServerMsg};
use quantum_platform::Containment;
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::Command;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::{oneshot, watch};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::{Message, protocol::WebSocketConfig};

const PING_EVERY: Duration = Duration::from_secs(10);
const PING_TIMEOUT: Duration = Duration::from_secs(30);
const STOP_TIMEOUT: Duration = Duration::from_secs(5);
const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
const STABLE_AFTER: Duration = Duration::from_secs(600);

/// Drivers are found only next to the server program, never by path (ADR-007).
pub fn resolve(name: &str) -> Result<(String, PathBuf), String> {
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(format!("unknown driver: {name}"));
    }
    let server = std::env::current_exe().map_err(|e| e.to_string())?;
    let path = server.with_file_name(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    if path.is_file() { Ok((name.into(), path)) } else { Err(format!("unknown driver: {name}")) }
}

/// What the link listener needs to accept one driver process.
struct Expected {
    /// Fires when the session ends.
    ended: oneshot::Sender<()>,
    stop: watch::Receiver<bool>,
    /// The name the server started it under.
    name: String,
    status: Arc<Mutex<Status>>,
}

/// What the API reports about a driver.
#[derive(Clone)]
pub struct Status {
    /// `starting`, `running`, `restarting` or `failed`.
    pub state: &'static str,
    pub pid: Option<u32>,
    pub restarts: u32,
}

impl Default for Status {
    fn default() -> Self {
        Status { state: "starting", pid: None, restarts: 0 }
    }
}

type Tokens = Arc<Mutex<HashMap<String, Expected>>>;

pub struct Supervisor {
    url: String,
    tokens: Tokens,
    containment: Arc<Containment>,
    restarts: u32,
}

impl Supervisor {
    pub async fn start(router: UnboundedSender<Input>, restarts: u32) -> std::io::Result<Self> {
        // Loopback only, whatever the client address is (LINK-050).
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("ws://{}", listener.local_addr()?);
        let tokens = Tokens::default();
        let (table, sender) = (tokens.clone(), router.clone());
        tokio::spawn(async move {
            let ids = Arc::new(AtomicU64::new(1));
            while let Ok((stream, _)) = listener.accept().await {
                let id = ids.fetch_add(1, Ordering::Relaxed);
                tokio::spawn(session(id, stream, table.clone(), sender.clone()));
            }
        });
        Ok(Supervisor { url, tokens, containment: Arc::new(Containment::new()?), restarts })
    }

    /// Keep a driver running until `stop` becomes true or it fails too often.
    pub fn supervise(&self, name: String, path: PathBuf, mut stop: watch::Receiver<bool>, status: Arc<Mutex<Status>>) -> JoinHandle<()> {
        let (url, tokens, containment) = (self.url.clone(), self.tokens.clone(), self.containment.clone());
        let restarts = self.restarts;
        tokio::spawn(async move {
            let mut failures = 0u32;
            let mut delay = Duration::from_secs(1);
            while !*stop.borrow() {
                let started = Instant::now();
                match run_once(&name, &path, &url, &tokens, &containment, stop.clone(), &status).await {
                    Ok(reason) => log(format!("driver {name}: {reason}")),
                    Err(e) => log(format!("driver {name}: {e}")),
                }
                if *stop.borrow() {
                    break;
                }
                if started.elapsed() >= STABLE_AFTER {
                    (failures, delay) = (0, Duration::from_secs(1));
                }
                failures += 1;
                if failures > restarts {
                    log(format!("driver {name}: failed {failures} times, giving up"));
                    let mut s = status.lock().expect("lock");
                    (s.state, s.pid) = ("failed", None);
                    break;
                }
                log(format!("driver {name}: restarting in {} s", delay.as_secs()));
                {
                    let mut s = status.lock().expect("lock");
                    (s.state, s.pid, s.restarts) = ("restarting", None, failures);
                }
                tokio::select! {
                    _ = tokio::time::sleep(delay) => {}
                    _ = stop.changed() => break,
                }
                delay = (delay * 2).min(Duration::from_secs(60));
            }
        })
    }
}

fn new_token() -> Result<String, String> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Start the process and wait until it, or its link, ends.
async fn run_once(
    name: &str,
    path: &std::path::Path,
    url: &str,
    tokens: &Tokens,
    containment: &Containment,
    mut stop: watch::Receiver<bool>,
    status: &Arc<Mutex<Status>>,
) -> Result<String, String> {
    let token = new_token()?;
    let (ended_tx, ended) = oneshot::channel();
    let expected = Expected { ended: ended_tx, stop: stop.clone(), name: name.into(), status: status.clone() };
    tokens.lock().expect("lock").insert(token.clone(), expected);

    let mut command = Command::new(path);
    command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = containment.spawn(command).map_err(|e| format!("cannot start: {e}"))?;
    // Held open until the child is gone: end of file tells the driver to exit.
    let mut stdin = child.stdin.take().ok_or("no standard input")?;
    // What a driver prints, including why it could not start, goes to the log.
    if let Some(stderr) = child.stderr.take() {
        let name = name.to_string();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                log(format!("driver {name}: {line}"));
            }
        });
    }
    status.lock().expect("lock").pid = child.id();
    stdin.write_all(format!("{url} {token}\n").as_bytes()).await.map_err(|e| e.to_string())?;
    if verbosity() > 0 {
        log(format!("driver {name}: started, pid {}", child.id().unwrap_or(0)));
    }

    let reason = tokio::select! {
        status = child.wait() => format!("exited ({})", status.map_err(|e| e.to_string())?),
        _ = ended => "link closed".to_string(),
        _ = stop.wait_for(|s| *s) => "stopping".to_string(),
    };
    tokens.lock().expect("lock").remove(&token);
    // Give it a moment to leave by itself, then make sure.
    if tokio::time::timeout(STOP_TIMEOUT, child.wait()).await.is_err() {
        drop(stdin);
        let _ = child.kill().await;
    }
    Ok(reason)
}

async fn session(id: u64, stream: TcpStream, tokens: Tokens, router: UnboundedSender<Input>) {
    let _ = stream.set_nodelay(true);
    let config = WebSocketConfig::default()
        .max_message_size(Some(quantum_link::MAX_FRAME))
        .max_frame_size(Some(quantum_link::MAX_FRAME));
    let accept = tokio_tungstenite::accept_async_with_config(stream, Some(config));
    let Ok(Ok(mut ws)) = tokio::time::timeout(HELLO_TIMEOUT, accept).await else { return };

    let Ok(Some(Ok(Message::Text(first)))) = tokio::time::timeout(HELLO_TIMEOUT, ws.next()).await else { return };
    let Ok(DriverMsg::Hello { major, token, name, .. }) = serde_json::from_str(&first) else { return };
    // Single use: removed whether or not the version is acceptable.
    let Some(mut expected) = tokens.lock().expect("lock").remove(&token) else { return };

    let text = |m: &ServerMsg| Message::text(serde_json::to_string(m).expect("message serialises"));
    if major != quantum_link::VERSION_MAJOR {
        let reason = format!("link protocol {major} is not supported; this server speaks {}", quantum_link::VERSION_MAJOR);
        log(format!("driver {name}: {reason}"));
        let _ = ws.send(text(&ServerMsg::Reject { reason })).await;
        return;
    }

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let _ = router.send(Input::DriverNew { id, tx, name: expected.name.clone() });
    expected.status.lock().expect("lock").state = "running";
    if ws.send(text(&ServerMsg::Welcome)).await.is_ok() {
        let mut ping = tokio::time::interval(PING_EVERY);
        let mut heard = Instant::now();
        let mut stopping = false;
        loop {
            let outgoing = tokio::select! {
                frame = ws.next() => {
                    heard = Instant::now();
                    match frame {
                        Some(Ok(Message::Text(t))) => match serde_json::from_str::<DriverMsg>(&t) {
                            Ok(message) => { let _ = router.send(Input::Driver { id, message }); }
                            Err(e) => { log(format!("driver {name}: bad message: {e}")); break; }
                        },
                        Some(Ok(Message::Binary(b))) => match quantum_link::decode_blob(&b) {
                            Some((header, at)) => {
                                let _ = router.send(Input::DriverBlob { id, header, data: b[at..].to_vec() });
                            }
                            None => { log(format!("driver {name}: bad image frame")); break; }
                        },
                        Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                        Some(Ok(_)) => {}
                    }
                    None
                }
                message = rx.recv() => match message {
                    Some(m) => Some(m),
                    None => break,
                },
                _ = ping.tick() => {
                    if heard.elapsed() > PING_TIMEOUT {
                        log(format!("driver {name}: not responding"));
                        break;
                    }
                    Some(ServerMsg::Ping)
                }
                _ = expected.stop.wait_for(|s| *s), if !stopping => {
                    stopping = true;
                    Some(ServerMsg::Shutdown)
                }
            };
            if let Some(m) = outgoing
                && ws.send(text(&m)).await.is_err() {
                    break;
                }
        }
    }
    let _ = router.send(Input::DriverGone { id });
    let _ = expected.ended.send(());
}
