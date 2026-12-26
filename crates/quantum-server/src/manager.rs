//! The drivers that are running, added and removed while the server runs.

use crate::drivers::{Status, Supervisor, resolve};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use tokio::sync::watch;
use tokio::task::JoinHandle;

struct Running {
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
    status: Arc<Mutex<Status>>,
}

#[derive(Debug)]
pub enum Refusal {
    Unknown(String),
    AlreadyRunning,
    NotRunning,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::Unknown(reason) => f.write_str(reason),
            Refusal::AlreadyRunning => f.write_str("the driver is already running"),
            Refusal::NotRunning => f.write_str("the driver is not running"),
        }
    }
}

pub struct Manager {
    supervisor: Supervisor,
    /// Held across a stop, so that requests for drivers take turns.
    running: tokio::sync::Mutex<BTreeMap<String, Running>>,
}

impl Manager {
    pub fn new(supervisor: Supervisor) -> Self {
        Manager { supervisor, running: Default::default() }
    }

    pub async fn start(&self, name: &str) -> Result<(), Refusal> {
        let (name, path) = resolve(name).map_err(Refusal::Unknown)?;
        let mut running = self.running.lock().await;
        // A driver that has given up may be started again.
        if running.get(&name).is_some_and(|r| !r.task.is_finished()) {
            return Err(Refusal::AlreadyRunning);
        }
        let (stop, stopped) = watch::channel(false);
        let status = Arc::new(Mutex::new(Status::default()));
        let task = self.supervisor.supervise(name.clone(), path, stopped, status.clone());
        running.insert(name, Running { stop, task, status });
        Ok(())
    }

    pub async fn stop(&self, name: &str) -> Result<(), Refusal> {
        let mut running = self.running.lock().await;
        let driver = running.remove(name).ok_or(Refusal::NotRunning)?;
        let _ = driver.stop.send(true);
        let _ = driver.task.await;
        Ok(())
    }

    pub async fn stop_all(&self) {
        let mut running = self.running.lock().await;
        let drivers = std::mem::take(&mut *running);
        drivers.values().for_each(|d| {
            let _ = d.stop.send(true);
        });
        for driver in drivers.into_values() {
            let _ = driver.task.await;
        }
    }

    pub async fn list(&self) -> Vec<(String, Status)> {
        let running = self.running.lock().await;
        running.iter().map(|(n, r)| (n.clone(), r.status.lock().expect("lock").clone())).collect()
    }
}
