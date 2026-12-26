//! One reader and one writer task per INDI client.

use crate::router::{Input, Outbound, timestamp};
use crate::log::log;
use crate::verbosity;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use quantum_indi::{XmlStream, escape};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::io::{AsyncWrite, AsyncWriteExt, BufWriter};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

/// Largest element accepted from a client.
const ELEMENT_LIMIT: usize = 1024 * 1024;
const MAX_CLIENTS: usize = 64;
/// Raw bytes encoded at a time; a multiple of 3 so the pieces join into one Base64 string.
const CHUNK: usize = 48 * 1024;

pub async fn accept(listener: TcpListener, router: UnboundedSender<Input>) -> std::io::Result<()> {
    let count = Arc::new(AtomicUsize::new(0));
    let mut next = 0u64;
    loop {
        let (stream, peer) = match listener.accept().await {
            Ok(c) => c,
            Err(e) => {
                log(format!("accept failed: {e}"));
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                continue;
            }
        };
        if count.load(Ordering::Relaxed) >= MAX_CLIENTS {
            log(format!("refusing {peer}: too many clients"));
            continue;
        }
        next += 1;
        if verbosity() > 0 {
            log(format!("client {next}: connected from {peer}"));
        }
        count.fetch_add(1, Ordering::Relaxed);
        let (router, count, id) = (router.clone(), count.clone(), next);
        tokio::spawn(async move {
            serve(id, stream, router).await;
            count.fetch_sub(1, Ordering::Relaxed);
            if verbosity() > 0 {
                log(format!("client {id}: gone"));
            }
        });
    }
}

async fn serve(id: u64, stream: TcpStream, router: UnboundedSender<Input>) {
    let _ = stream.set_nodelay(true);
    let (read, write) = stream.into_split();
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let queued = Arc::new(AtomicUsize::new(0));
    let _ = router.send(Input::ClientNew { id, tx, queued: queued.clone() });
    let mut writer = tokio::spawn(write_loop(write, rx, queued));

    let mut xml = XmlStream::new(read, ELEMENT_LIMIT);
    loop {
        tokio::select! {
            element = xml.next() => match element {
                Ok(Some(element)) => {
                    let _ = router.send(Input::ClientElement { id, element });
                }
                Ok(None) => break,
                Err(e) => {
                    log(format!("client {id}: {e}"));
                    break;
                }
            },
            // The writer ends when the router drops this client or the socket fails.
            _ = &mut writer => break,
        }
    }
    let _ = router.send(Input::ClientGone { id });
    writer.abort();
}

async fn write_loop(write: impl AsyncWrite + Unpin, mut rx: UnboundedReceiver<Outbound>, queued: Arc<AtomicUsize>) -> std::io::Result<()> {
    let mut out = BufWriter::with_capacity(64 * 1024, write);
    while let Some(message) = rx.recv().await {
        let size = message.size();
        match message {
            Outbound::Xml(s) => out.write_all(s.as_bytes()).await?,
            Outbound::Blob { header, data } => {
                let open = format!(
                    "<setBLOBVector device=\"{}\" name=\"{}\" state=\"Ok\" timestamp=\"{}\"><oneBLOB name=\"{}\" size=\"{}\" enclen=\"{}\" format=\"{}\">\n",
                    escape(&header.device), escape(&header.property), timestamp(), escape(&header.element),
                    data.len(), data.len().div_ceil(3) * 4, escape(&header.format)
                );
                out.write_all(open.as_bytes()).await?;
                let mut text = String::with_capacity(CHUNK / 3 * 4);
                for chunk in data.chunks(CHUNK) {
                    text.clear();
                    STANDARD.encode_string(chunk, &mut text);
                    out.write_all(text.as_bytes()).await?;
                }
                out.write_all(b"\n</oneBLOB></setBLOBVector>\n").await?;
            }
        }
        queued.fetch_sub(size, Ordering::Relaxed);
        if rx.is_empty() {
            out.flush().await?;
        }
    }
    Ok(())
}
