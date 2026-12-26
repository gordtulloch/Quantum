//! Driver framework (SDD 4.6). A driver implements [`Driver`]; the framework handles the server link.

use futures_util::{SinkExt, StreamExt};
pub use quantum_model::{Kind, Perm, Property, Rule, State, Value, Values, interface};
use quantum_link::{BlobHeader, DriverMsg, ServerMsg};
use std::io::BufRead;
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::{Message, protocol::WebSocketConfig};

mod device;
pub use device::{Device, Simple, Writes, run_device};

pub type Error = Box<dyn std::error::Error + Send + Sync>;

const TICK: Duration = Duration::from_millis(100);

pub trait Driver: Send {
    fn name(&self) -> &str;
    /// Define the initial properties and subscriptions.
    fn start(&mut self, ctx: &mut Ctx);
    /// A client request, already validated by the server.
    fn write(&mut self, ctx: &mut Ctx, device: &str, property: &str, values: &Values);
    fn snoop(&mut self, _ctx: &mut Ctx, _property: &Property) {}
    fn snoop_gone(&mut self, _ctx: &mut Ctx, _device: &str, _property: &str) {}
    /// The server has asked the driver to leave: release the hardware.
    fn stop(&mut self, _ctx: &mut Ctx) {}
    /// Called about every 100 ms with the time since the previous call.
    fn tick(&mut self, ctx: &mut Ctx, dt: f64);
}

enum Out {
    Msg(DriverMsg),
    Blob(BlobHeader, Vec<u8>),
}

/// The driver's view of its own properties, and its outgoing queue.
#[derive(Default)]
pub struct Ctx {
    properties: Vec<Property>,
    out: Vec<Out>,
}

impl Ctx {
    pub fn define(&mut self, p: Property) {
        self.out.push(Out::Msg(DriverMsg::Define { property: p.clone() }));
        match self.index(&p.device, &p.name) {
            Some(i) => self.properties[i] = p,
            None => self.properties.push(p),
        }
    }

    pub fn delete(&mut self, device: &str, name: &str) {
        if let Some(i) = self.index(device, name) {
            self.properties.remove(i);
            self.out.push(Out::Msg(DriverMsg::Delete { device: device.into(), property: Some(name.into()) }));
        }
    }

    /// Names of a device's defined properties.
    pub fn names(&self, device: &str) -> Vec<String> {
        self.properties.iter().filter(|p| p.device == device).map(|p| p.name.clone()).collect()
    }

    fn index(&self, device: &str, name: &str) -> Option<usize> {
        self.properties.iter().position(|p| p.device == device && p.name == name)
    }

    pub fn get(&self, device: &str, name: &str) -> Option<&Property> {
        self.index(device, name).map(|i| &self.properties[i])
    }

    pub fn number(&self, device: &str, name: &str, element: &str) -> f64 {
        self.get(device, name).and_then(|p| p.number_value(element)).unwrap_or(0.0)
    }

    pub fn is_on(&self, device: &str, name: &str, element: &str) -> bool {
        self.get(device, name).is_some_and(|p| p.is_on(element))
    }

    /// Change values and state, and publish the property.
    pub fn update(&mut self, device: &str, name: &str, state: State, values: &Values) {
        if let Some(i) = self.index(device, name) {
            let p = &mut self.properties[i];
            p.apply(values);
            p.state = state;
            let msg = DriverMsg::Update { device: device.into(), property: name.into(), state, elements: p.values() };
            self.out.push(Out::Msg(msg));
        }
    }

    pub fn set_numbers(&mut self, device: &str, name: &str, state: State, values: &[(&str, f64)]) {
        let values = values.iter().map(|&(n, v)| (n.to_string(), Value::Number(v))).collect();
        self.update(device, name, state, &values);
    }

    pub fn set_switches(&mut self, device: &str, name: &str, state: State, values: &[(&str, bool)]) {
        let values = values.iter().map(|&(n, v)| (n.to_string(), Value::Switch(v))).collect();
        self.update(device, name, state, &values);
    }

    pub fn message(&mut self, device: &str, text: impl Into<String>) {
        self.out.push(Out::Msg(DriverMsg::Message { device: device.into(), text: text.into() }));
    }

    pub fn subscribe(&mut self, device: &str, property: &str) {
        self.out.push(Out::Msg(DriverMsg::Subscribe { device: device.into(), property: property.into() }));
    }

    pub fn unsubscribe(&mut self, device: &str, property: &str) {
        self.out.push(Out::Msg(DriverMsg::Unsubscribe { device: device.into(), property: property.into() }));
    }

    pub fn blob(&mut self, device: &str, property: &str, element: &str, format: &str, data: Vec<u8>) {
        let h = BlobHeader { device: device.into(), property: property.into(), element: element.into(), format: format.into() };
        self.out.push(Out::Blob(h, data));
    }

    // Standard behaviour shared by every device.

    /// Define `CONNECTION` and `DRIVER_INFO` for a device.
    pub fn define_device(&mut self, device: &str, interface: u32, exec: &str) {
        self.define(Property::switch(device, "CONNECTION", Perm::ReadWrite, Rule::OneOfMany,
            &[("CONNECT", false), ("DISCONNECT", true)]));
        self.define(Property::text(device, "DRIVER_INFO", Perm::ReadOnly, &[
            ("DRIVER_NAME", device),
            ("DRIVER_EXEC", exec),
            ("DRIVER_VERSION", env!("CARGO_PKG_VERSION")),
            ("DRIVER_INTERFACE", &interface.to_string()),
        ]));
    }

    /// Handle a `CONNECTION` write. Returns the new state if it changed.
    pub fn connection(&mut self, device: &str, values: &Values) -> Option<bool> {
        let was = self.is_on(device, "CONNECTION", "CONNECT");
        let want = values.iter().find_map(|(n, v)| match (n.as_str(), v) {
            ("CONNECT", Value::Switch(true)) => Some(true),
            ("DISCONNECT", Value::Switch(true)) => Some(false),
            _ => None,
        })?;
        self.set_switches(device, "CONNECTION", State::Ok, &[("CONNECT", want), ("DISCONNECT", !want)]);
        (was != want).then_some(want)
    }
}

/// Run a driver until the server closes the link or asks it to stop.
///
/// The server passes the link address and a single-use token as one line on standard input, which
/// stays open for as long as the server lives (ADR-006).
pub fn run(mut driver: impl Driver) -> Result<(), Error> {
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    let (url, token) = line.trim().split_once(' ')
        .ok_or("this program is a Quantum driver and is started by the quantum server")?;

    // Watchdog on its own thread, so a hung driver still exits when the server goes away.
    std::thread::spawn(|| {
        let mut sink = String::new();
        while matches!(std::io::stdin().lock().read_line(&mut sink), Ok(n) if n > 0) {
            sink.clear();
        }
        std::process::exit(0);
    });

    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    runtime.block_on(serve(&mut driver, url, token))
}

async fn serve(driver: &mut impl Driver, url: &str, token: &str) -> Result<(), Error> {
    let config = WebSocketConfig::default()
        .max_message_size(Some(quantum_link::MAX_FRAME))
        .max_frame_size(Some(quantum_link::MAX_FRAME));
    let (mut ws, _) = tokio_tungstenite::connect_async_with_config(url, Some(config), true).await?;

    let hello = DriverMsg::Hello {
        major: quantum_link::VERSION_MAJOR,
        minor: quantum_link::VERSION_MINOR,
        token: token.into(),
        name: driver.name().into(),
    };
    ws.send(Message::text(serde_json::to_string(&hello)?)).await?;

    let mut ctx = Ctx::default();
    let mut ticker = tokio::time::interval(TICK);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last = Instant::now();

    loop {
        tokio::select! {
            frame = ws.next() => {
                let Some(frame) = frame else {
                    driver.stop(&mut ctx);
                    return Ok(());
                };
                let Message::Text(text) = frame? else { continue };
                match serde_json::from_str::<ServerMsg>(&text)? {
                    ServerMsg::Welcome => driver.start(&mut ctx),
                    ServerMsg::Reject { reason } => return Err(reason.into()),
                    ServerMsg::Write { device, property, elements } => driver.write(&mut ctx, &device, &property, &elements),
                    ServerMsg::Snoop { property } => driver.snoop(&mut ctx, &property),
                    ServerMsg::SnoopGone { device, property } => driver.snoop_gone(&mut ctx, &device, &property),
                    ServerMsg::Ping => ctx.out.push(Out::Msg(DriverMsg::Pong)),
                    ServerMsg::Shutdown => {
                        driver.stop(&mut ctx);
                        return Ok(());
                    }
                }
            }
            _ = ticker.tick() => {
                let dt = last.elapsed().as_secs_f64();
                last = Instant::now();
                driver.tick(&mut ctx, dt);
            }
        }
        for out in ctx.out.drain(..) {
            let message = match out {
                Out::Msg(m) => Message::text(serde_json::to_string(&m)?),
                Out::Blob(h, data) => Message::binary(quantum_link::encode_blob(&h, &data)),
            };
            ws.send(message).await?;
        }
    }
}
