//! The `quantum` server: INDI clients on one side, driver processes on the other.

mod clients;
mod drivers;
mod router;

use clap::Parser;
use std::net::IpAddr;
use std::process::ExitCode;
use std::sync::atomic::{AtomicU8, Ordering};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch};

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
    /// Drivers to start, for example indi_simulator_telescope.
    #[arg(required = true)]
    drivers: Vec<String>,
}

static VERBOSITY: AtomicU8 = AtomicU8::new(0);

pub fn verbosity() -> u8 {
    VERBOSITY.load(Ordering::Relaxed)
}

/// Write a time-stamped line to standard error.
pub fn log(text: impl AsRef<str>) {
    eprintln!("{}: {}", router::timestamp(), text.as_ref());
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = Args::parse();
    VERBOSITY.store(args.verbose, Ordering::Relaxed);
    match run(args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            log(format!("error: {e}"));
            ExitCode::FAILURE
        }
    }
}

async fn run(args: Args) -> Result<(), Box<dyn std::error::Error>> {
    // Resolve every driver before opening anything, so a typing mistake is reported at once.
    let executables = args.drivers.iter().map(|d| drivers::resolve(d)).collect::<Result<Vec<_>, _>>()?;

    let listener = TcpListener::bind((args.bind, args.port))
        .await
        .map_err(|e| format!("cannot listen on {}:{}: {e}", args.bind, args.port))?;
    if !args.bind.is_loopback() {
        log(format!("warning: listening on {}; INDI has no authentication", args.bind));
    }

    let (router_tx, router_rx) = mpsc::unbounded_channel();
    tokio::spawn(router::run(router_rx));

    let (stop_tx, stop_rx) = watch::channel(false);
    let supervisor = drivers::Supervisor::start(router_tx.clone(), args.restarts, stop_rx).await?;
    let tasks: Vec<_> = executables.into_iter().map(|(name, path)| supervisor.supervise(name, path)).collect();

    log(format!("listening for INDI clients on {}:{}", args.bind, args.port));
    tokio::select! {
        r = clients::accept(listener, router_tx) => r?,
        r = tokio::signal::ctrl_c() => r?,
    }

    log("shutting down");
    let _ = stop_tx.send(true);
    for task in tasks {
        let _ = task.await;
    }
    Ok(())
}
