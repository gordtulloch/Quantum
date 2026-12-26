//! The single task that owns the model (SDD 3.3). Everything changes through its messages, so
//! ordering is preserved and no locks guard the model.

use crate::log::log;
use crate::verbosity;
use quantum_indi::{Element, def_xml, del_xml, message_xml, parse_new, set_xml};
use quantum_link::{BlobHeader, DriverMsg, ServerMsg};
use quantum_model::{Kind, Property};
use quantum_sky::fits::timestamp as format_time;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::SystemTime;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

/// A client that falls this far behind is disconnected (INDI-110).
const CLIENT_LIMIT: usize = 128 * 1024 * 1024;

pub fn timestamp() -> String {
    format_time(SystemTime::now())
}

/// Queued for one client.
pub enum Outbound {
    Xml(Arc<str>),
    Blob { header: Arc<BlobHeader>, data: Arc<Vec<u8>> },
}

impl Outbound {
    pub fn size(&self) -> usize {
        match self {
            Outbound::Xml(s) => s.len(),
            Outbound::Blob { data, .. } => data.len(),
        }
    }
}

pub enum Input {
    ClientNew { id: u64, tx: UnboundedSender<Outbound>, queued: Arc<AtomicUsize> },
    ClientElement { id: u64, element: Element },
    ClientGone { id: u64 },
    DriverNew { id: u64, tx: UnboundedSender<ServerMsg>, name: String },
    /// Which devices each running driver has defined.
    Devices { reply: tokio::sync::oneshot::Sender<HashMap<String, Vec<String>>> },
    Driver { id: u64, message: DriverMsg },
    DriverBlob { id: u64, header: BlobHeader, data: Vec<u8> },
    DriverGone { id: u64 },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BlobPolicy {
    Never,
    Also,
    Only,
}

struct Client {
    tx: UnboundedSender<Outbound>,
    queued: Arc<AtomicUsize>,
    /// `getProperties` requests: (device, property); `None` means all.
    wants: Vec<(Option<String>, Option<String>)>,
    blobs: HashMap<(String, Option<String>), BlobPolicy>,
}

impl Client {
    fn wants(&self, device: &str, name: Option<&str>) -> bool {
        self.wants.iter().any(|(d, n)| {
            d.as_deref().is_none_or(|d| d == device) && (n.is_none() || name.is_none() || n.as_deref() == name)
        })
    }

    fn blob_policy(&self, device: &str, name: &str) -> BlobPolicy {
        let get = |n: Option<&str>| self.blobs.get(&(device.to_string(), n.map(str::to_string))).copied();
        get(Some(name)).or_else(|| get(None)).unwrap_or(BlobPolicy::Never)
    }

    /// BLOB-only clients receive nothing but images for that device.
    fn only_blobs(&self, device: &str, name: &str) -> bool {
        self.blob_policy(device, name) == BlobPolicy::Only
    }
}

struct Device {
    owner: u64,
    properties: Vec<Property>,
}

#[derive(Default)]
struct Router {
    clients: HashMap<u64, Client>,
    drivers: HashMap<u64, UnboundedSender<ServerMsg>>,
    driver_names: HashMap<u64, String>,
    devices: HashMap<String, Device>,
    /// (device, property) → drivers subscribed to it, whether or not it exists yet.
    snoops: HashMap<(String, String), HashSet<u64>>,
}

pub async fn run(mut input: UnboundedReceiver<Input>) {
    let mut router = Router::default();
    while let Some(message) = input.recv().await {
        router.handle(message);
    }
}

impl Router {
    fn handle(&mut self, input: Input) {
        match input {
            Input::ClientNew { id, tx, queued } => {
                self.clients.insert(id, Client { tx, queued, wants: Vec::new(), blobs: HashMap::new() });
            }
            Input::ClientGone { id } => {
                self.clients.remove(&id);
            }
            Input::ClientElement { id, element } => self.client(id, element),
            Input::DriverNew { id, tx, name } => {
                self.drivers.insert(id, tx);
                self.driver_names.insert(id, name);
            }
            Input::Devices { reply } => {
                let mut devices: HashMap<String, Vec<String>> = HashMap::new();
                for (device, d) in &self.devices {
                    if let Some(driver) = self.driver_names.get(&d.owner) {
                        devices.entry(driver.clone()).or_default().push(device.clone());
                    }
                }
                devices.values_mut().for_each(|d| d.sort());
                let _ = reply.send(devices);
            }
            Input::Driver { id, message } => self.driver(id, message),
            Input::DriverBlob { id, header, data } => self.blob(id, header, data),
            Input::DriverGone { id } => self.driver_gone(id),
        }
    }

    /// Queue for one client, dropping the client if it is too far behind.
    fn send(&mut self, id: u64, message: Outbound) {
        let Some(c) = self.clients.get(&id) else { return };
        let size = message.size();
        if c.queued.fetch_add(size, Ordering::Relaxed) + size > CLIENT_LIMIT || c.tx.send(message).is_err() {
            log(format!("client {id}: disconnected (not reading)"));
            self.clients.remove(&id);
        }
    }

    fn broadcast(&mut self, xml: String, filter: impl Fn(&Client) -> bool) {
        let xml: Arc<str> = xml.into();
        let ids: Vec<u64> = self.clients.iter().filter(|(_, c)| filter(c)).map(|(id, _)| *id).collect();
        for id in ids {
            self.send(id, Outbound::Xml(xml.clone()));
        }
    }

    fn property(&self, device: &str, name: &str) -> Option<&Property> {
        self.devices.get(device)?.properties.iter().find(|p| p.name == name)
    }

    fn client(&mut self, id: u64, e: Element) {
        if verbosity() > 2 {
            log(format!("client {id}: <{}> {:?}", e.tag, e.attrs));
        }
        let device = e.attr("device").map(str::to_string);
        let name = e.attr("name").map(str::to_string);
        match e.tag.as_str() {
            "getProperties" => {
                let Some(c) = self.clients.get_mut(&id) else { return };
                let want = (device.clone(), name.clone());
                if !c.wants.contains(&want) && c.wants.len() < 1000 {
                    c.wants.push(want);
                }
                let now = timestamp();
                let mut defs = String::new();
                let mut devices: Vec<_> = self.devices.iter().collect();
                devices.sort_by_key(|(n, _)| n.as_str());
                for (_, d) in devices.iter().filter(|(n, _)| device.as_deref().is_none_or(|w| w == n.as_str())) {
                    for p in d.properties.iter().filter(|p| name.as_deref().is_none_or(|w| w == p.name)) {
                        defs.push_str(&def_xml(p, &now));
                    }
                }
                if !defs.is_empty() {
                    self.send(id, Outbound::Xml(defs.into()));
                }
            }
            "enableBLOB" => {
                let (Some(c), Some(device)) = (self.clients.get_mut(&id), device) else { return };
                let policy = match e.text.trim() {
                    "Also" => BlobPolicy::Also,
                    "Only" => BlobPolicy::Only,
                    _ => BlobPolicy::Never,
                };
                if c.blobs.len() < 1000 {
                    c.blobs.insert((device, name), policy);
                }
            }
            "pingRequest" => {
                let uid = e.attr("uid").unwrap_or_default();
                let reply = format!("<pingReply uid=\"{}\"/>\n", quantum_indi::escape(uid));
                self.send(id, Outbound::Xml(reply.into()));
            }
            tag if tag.starts_with("new") => {
                let Some((device, name, values)) = parse_new(&e) else {
                    log(format!("client {id}: unusable <{tag}>"));
                    return;
                };
                let Some(p) = self.property(&device, &name) else { return };
                if let Err(reason) = p.validate(&values) {
                    // Tell clients, and restate the current value so their view is correct.
                    let now = timestamp();
                    let mut xml = message_xml(&device, &format!("[WARNING] {reason}"), &now);
                    if !matches!(p.kind, Kind::Blob(_)) {
                        xml.push_str(&set_xml(p, &now));
                    }
                    self.send(id, Outbound::Xml(xml.into()));
                    return;
                }
                let owner = self.devices[&device].owner;
                if let Some(tx) = self.drivers.get(&owner) {
                    let _ = tx.send(ServerMsg::Write { device, property: name, elements: values });
                }
            }
            _ => {}
        }
    }

    fn driver(&mut self, id: u64, message: DriverMsg) {
        let now = timestamp();
        match message {
            DriverMsg::Define { property: p } => {
                let device = self.devices.entry(p.device.clone()).or_insert(Device { owner: id, properties: Vec::new() });
                if device.owner != id {
                    log(format!("device name {:?} is already in use; definition ignored", p.device));
                    return;
                }
                match device.properties.iter_mut().find(|x| x.name == p.name) {
                    Some(existing) => *existing = p.clone(),
                    None => device.properties.push(p.clone()),
                }
                self.broadcast(def_xml(&p, &now), |c| c.wants(&p.device, Some(&p.name)) && !c.only_blobs(&p.device, &p.name));
                self.notify_snoopers(&p);
            }
            DriverMsg::Update { device, property, state, elements } => {
                let Some(d) = self.devices.get_mut(&device).filter(|d| d.owner == id) else { return };
                let Some(p) = d.properties.iter_mut().find(|p| p.name == property) else { return };
                p.apply(&elements);
                p.state = state;
                let p = p.clone();
                self.broadcast(set_xml(&p, &now), |c| c.wants(&device, Some(&property)) && !c.only_blobs(&device, &property));
                self.notify_snoopers(&p);
            }
            DriverMsg::Delete { device, property } => self.delete(id, &device, property.as_deref()),
            DriverMsg::Message { device, text } => {
                log(format!("{device}: {text}"));
                self.broadcast(message_xml(&device, &text, &now), |c| c.wants(&device, None));
            }
            DriverMsg::Subscribe { device, property } => {
                let current = self.property(&device, &property).cloned();
                self.snoops.entry((device, property)).or_default().insert(id);
                if let (Some(property), Some(tx)) = (current, self.drivers.get(&id)) {
                    let _ = tx.send(ServerMsg::Snoop { property });
                }
            }
            DriverMsg::Unsubscribe { device, property } => {
                if let Some(set) = self.snoops.get_mut(&(device, property)) {
                    set.remove(&id);
                }
            }
            DriverMsg::Hello { .. } | DriverMsg::Pong => {}
        }
    }

    fn notify_snoopers(&mut self, p: &Property) {
        let Some(set) = self.snoops.get(&(p.device.clone(), p.name.clone())) else { return };
        for id in set {
            if let Some(tx) = self.drivers.get(id) {
                let _ = tx.send(ServerMsg::Snoop { property: p.clone() });
            }
        }
    }

    fn delete(&mut self, owner: u64, device: &str, name: Option<&str>) {
        let Some(d) = self.devices.get_mut(device).filter(|d| d.owner == owner) else { return };
        let removed: Vec<String> = d.properties.iter().filter(|p| name.is_none_or(|n| n == p.name)).map(|p| p.name.clone()).collect();
        d.properties.retain(|p| !removed.contains(&p.name));
        if name.is_none() {
            self.devices.remove(device);
        }
        for property in &removed {
            if let Some(set) = self.snoops.get(&(device.to_string(), property.clone())) {
                for id in set {
                    if let Some(tx) = self.drivers.get(id) {
                        let _ = tx.send(ServerMsg::SnoopGone { device: device.into(), property: property.clone() });
                    }
                }
            }
        }
        self.broadcast(del_xml(device, name, &timestamp()), |c| c.wants(device, name));
    }

    fn blob(&mut self, id: u64, header: BlobHeader, data: Vec<u8>) {
        if self.devices.get(&header.device).is_none_or(|d| d.owner != id) {
            return;
        }
        let ids: Vec<u64> = self
            .clients
            .iter()
            .filter(|(_, c)| c.wants(&header.device, Some(&header.property)) && c.blob_policy(&header.device, &header.property) != BlobPolicy::Never)
            .map(|(id, _)| *id)
            .collect();
        let (header, data) = (Arc::new(header), Arc::new(data));
        for id in ids {
            self.send(id, Outbound::Blob { header: header.clone(), data: data.clone() });
        }
    }

    fn driver_gone(&mut self, id: u64) {
        self.drivers.remove(&id);
        self.driver_names.remove(&id);
        self.snoops.values_mut().for_each(|set| {
            set.remove(&id);
        });
        let devices: Vec<String> = self.devices.iter().filter(|(_, d)| d.owner == id).map(|(n, _)| n.clone()).collect();
        for device in devices {
            self.delete(id, &device, None);
        }
    }
}
