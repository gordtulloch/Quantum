//! The `quantum` server: INDI clients on one side, driver processes on the other, and a
//! management API beside them.

mod api;
mod catalogue;
mod clients;
mod drivers;
mod log;
mod manager;
mod router;

use crate::log::log;
use clap::Parser;
use std::net::IpAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Instant;
use tokio::net::TcpListener;
use tokio::sync::{Notify, mpsc};

/// INDI-compatible device server. A subset of `indiserver`'s options is supported so far.
#[derive(Parser)]
#[command(name = "quantum", version)]
struct Args {
    /// TCP port for INDI clients.
    #[arg(short = 'p', default_value_t = 7624)]
    port: u16,
    /// Verbosity; repeat for more.
    #[arg(short = 'v', action = clap::ArgAction::Count)]
    verbose: u8,
    /// Maximum restarts of a failing driver.
    #[arg(short = 'r', default_value_t = 10)]
    restarts: u32,
    /// Address to listen on for clients. INDI has no authentication.
    #[arg(long, default_value = "127.0.0.1")]
    bind: IpAddr,
    /// Port for the management API, on this computer only. Default: the INDI port plus one;
    /// 0 turns the API off.
    #[arg(long)]
    api_port: Option<u16>,
    /// Exit when standard input closes, which it does when the starting program ends.
    #[arg(long)]
    stop_with_parent: bool,
    /// Print the installed drivers as JSON and exit.
    #[arg(long)]
    list_drivers: bool,
    /// Drivers to start, for example indi_simulator_telescope.
    drivers: Vec<String>,
}

static VERBOSITY: AtomicU8 = AtomicU8::new(0);

pub fn verbosity() -> u8 {
    VERBOSITY.load(Ordering::Relaxed)
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = Args::parse();
    VERBOSITY.store(args.verbose, Ordering::Relaxed);
    if args.list_drivers {
        println!("{}", serde_json::Value::from(catalogue::installed()));
        return ExitCode::SUCCESS;
    }
    match run(args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            log(format!("error: {e}"));
            ExitCode::FAILURE
        }
    }
}

fn new_token() -> Result<String, String> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Tell programs run by the same user how to reach this server (GAL-060).
fn write_information(port: u16, api_port: u16, token: &str) -> std::io::Result<PathBuf> {
    let folder = quantum_platform::config_dir()
        .ok_or_else(|| std::io::Error::other("no configuration folder"))?;
    std::fs::create_dir_all(&folder)?;
    let path = folder.join(format!("server-{port}.json"));
    let information = serde_json::json!({
        "pid": std::process::id(), "indi_port": port, "api_port": api_port,
        "token": token, "version": env!("CARGO_PKG_VERSION"),
    });
    let temporary = path.with_extension("tmp");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    // On Windows the folder under the user's profile is already private.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    std::io::Write::write_all(&mut options.open(&temporary)?, information.to_string().as_bytes())?;
    std::fs::rename(temporary, &path)?;
    Ok(path)
}

async fn run(args: Args) -> Result<(), Box<dyn std::error::Error>> {
    // Resolve every driver before opening anything, so a typing mistake is reported at once.
    for driver in &args.drivers {
        drivers::resolve(driver)?;
    }

    let listener = TcpListener::bind((args.bind, args.port))
        .await
        .map_err(|e| format!("cannot listen on {}:{}: {e}", args.bind, args.port))?;
    if !args.bind.is_loopback() {
        log(format!("warning: listening on {}; INDI has no authentication", args.bind));
    }
    let api_port = args.api_port.unwrap_or_else(|| args.port.saturating_add(1));
    let api_listener = match api_port {
        0 => None,
        port => Some(
            TcpListener::bind(("127.0.0.1", port))
                .await
                .map_err(|e| format!("cannot listen on 127.0.0.1:{port} for the API: {e}"))?,
        ),
    };

    let (router_tx, router_rx) = mpsc::unbounded_channel();
    tokio::spawn(router::run(router_rx));
    let supervisor = drivers::Supervisor::start(router_tx.clone(), args.restarts).await?;
    let manager = Arc::new(manager::Manager::new(supervisor));
    for driver in &args.drivers {
        manager.start(driver).await.map_err(|e| format!("{driver}: {e}"))?;
    }

    let shutdown = Arc::new(Notify::new());
    let mut information = None;
    if let Some(api_listener) = api_listener {
        let token = new_token()?;
        information = Some(write_information(args.port, api_port, &token)?);
        let api = Arc::new(api::Api {
            manager: manager.clone(), router: router_tx.clone(), token,
            indi_port: args.port, api_port, started: Instant::now(), shutdown: shutdown.clone(),
        });
        tokio::spawn(api::serve(api_listener, api));
        log(format!("management API on 127.0.0.1:{api_port}"));
    }

    // Read on a plain thread: the read cannot be cancelled, and must not hold up shutdown.
    if args.stop_with_parent {
        let shutdown = shutdown.clone();
        std::thread::spawn(move || {
            let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
            log("the program that started the server has gone");
            shutdown.notify_one();
        });
    }

    log(format!("listening for INDI clients on {}:{}", args.bind, args.port));
    let result = tokio::select! {
        r = clients::accept(listener, router_tx) => r,
        r = tokio::signal::ctrl_c() => r,
        _ = shutdown.notified() => Ok(()),
    };

    log("shutting down");
    manager.stop_all().await;
    if let Some(path) = information {
        let _ = std::fs::remove_file(path);
    }
    // Let an API reply in flight reach its caller.
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    Ok(result?)
}
