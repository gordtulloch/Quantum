//! Behaviour every single-device driver shares: connecting, disconnecting and saved settings
//! (SDK-040). A driver implements [`Device`] and is run with [`run_device`].

use crate::{Ctx, Driver, Error, Perm, Property, Rule, State, Value, Values, run};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub trait Device: Send {
    fn name(&self) -> &'static str;
    fn exec(&self) -> &'static str;
    fn interface(&self) -> u32;
    /// Define the properties that exist while connected, and make subscriptions.
    fn connect(&mut self, ctx: &mut Ctx);
    /// Drop work in progress and subscriptions. The properties are removed by the caller.
    fn disconnect(&mut self, _ctx: &mut Ctx) {}
    /// A validated client request for one of the connected properties.
    fn write(&mut self, ctx: &mut Ctx, property: &str, values: &Values);
    fn snoop(&mut self, _ctx: &mut Ctx, _property: &Property) {}
    fn snoop_gone(&mut self, _ctx: &mut Ctx, _device: &str, _property: &str) {}
    /// Called about every 100 ms while connected.
    fn tick(&mut self, _ctx: &mut Ctx, _dt: f64) {}
    /// Properties that "Save configuration" keeps.
    fn saved(&self) -> &'static [&'static str] {
        &[]
    }
}

/// Helpers for reading a client's values.
pub trait Writes {
    fn number(&self, element: &str) -> Option<f64>;
    fn on(&self, element: &str) -> bool;
}

impl Writes for Values {
    fn number(&self, element: &str) -> Option<f64> {
        self.iter().find_map(|(n, v)| match v {
            Value::Number(x) if n == element => Some(*x),
            _ => None,
        })
    }

    fn on(&self, element: &str) -> bool {
        self.iter().any(|(n, v)| n == element && *v == Value::Switch(true))
    }
}

type Saved = BTreeMap<String, Values>;

/// Folder for saved settings: `QUANTUM_CONFIG`, else the user's configuration folder.
fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("QUANTUM_CONFIG") {
        return Some(dir.into());
    }
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    Some(base?.join("Quantum"))
}

pub struct Simple<D: Device> {
    device: D,
    defaults: Saved,
}

impl<D: Device> Simple<D> {
    pub fn new(device: D) -> Self {
        Simple { device, defaults: Saved::new() }
    }

    fn file(&self) -> Option<PathBuf> {
        Some(config_dir()?.join(format!("{}.json", self.device.name())))
    }

    fn connected(&self, ctx: &Ctx) -> bool {
        ctx.is_on(self.device.name(), "CONNECTION", "CONNECT")
    }

    fn current(&self, ctx: &Ctx) -> Saved {
        let name = self.device.name();
        self.device
            .saved()
            .iter()
            .filter_map(|p| Some((p.to_string(), ctx.get(name, p)?.values())))
            .collect()
    }

    /// Apply settings as if a client had written them, ignoring any that no longer fit.
    fn apply(&mut self, ctx: &mut Ctx, settings: &Saved) {
        for (property, values) in settings {
            let fits = ctx.get(self.device.name(), property).is_some_and(|p| p.validate(values).is_ok());
            if fits && self.device.saved().contains(&property.as_str()) {
                self.device.write(ctx, property, values);
            }
        }
    }

    fn load(&mut self, ctx: &mut Ctx) -> Result<bool, Error> {
        let Some(path) = self.file().filter(|p| p.exists()) else { return Ok(false) };
        let settings: Saved = serde_json::from_slice(&std::fs::read(path)?)?;
        self.apply(ctx, &settings);
        Ok(true)
    }

    fn save(&self, ctx: &Ctx) -> Result<(), Error> {
        let path = self.file().ok_or("no configuration folder")?;
        std::fs::create_dir_all(path.parent().ok_or("no configuration folder")?)?;
        // Written whole, then renamed, so a crash never leaves half a file.
        let temporary = path.with_extension("tmp");
        std::fs::write(&temporary, serde_json::to_vec_pretty(&self.current(ctx))?)?;
        std::fs::rename(temporary, path)?;
        Ok(())
    }

    fn configure(&mut self, ctx: &mut Ctx, values: &Values) {
        let result = if values.on("CONFIG_SAVE") {
            self.save(ctx)
        } else if values.on("CONFIG_LOAD") {
            self.load(ctx).map(|_| ())
        } else {
            let defaults = self.defaults.clone();
            self.apply(ctx, &defaults);
            Ok(())
        };
        let state = match result {
            Ok(()) => State::Ok,
            Err(e) => {
                ctx.message(self.device.name(), format!("[ERROR] Configuration: {e}"));
                State::Alert
            }
        };
        let off = [("CONFIG_LOAD", false), ("CONFIG_SAVE", false), ("CONFIG_DEFAULT", false)];
        ctx.set_switches(self.device.name(), "CONFIG_PROCESS", state, &off);
    }
}

impl<D: Device> Driver for Simple<D> {
    fn name(&self) -> &str {
        self.device.exec()
    }

    fn start(&mut self, ctx: &mut Ctx) {
        let name = self.device.name();
        ctx.define_device(name, self.device.interface(), self.device.exec());
        ctx.define(Property::switch(name, "CONFIG_PROCESS", Perm::ReadWrite, Rule::AtMostOne,
            &[("CONFIG_LOAD", false), ("CONFIG_SAVE", false), ("CONFIG_DEFAULT", false)]));
    }

    fn write(&mut self, ctx: &mut Ctx, device: &str, property: &str, values: &Values) {
        match property {
            "CONNECTION" => match ctx.connection(device, values) {
                Some(true) => {
                    self.device.connect(ctx);
                    self.defaults = self.current(ctx);
                    if let Err(e) = self.load(ctx) {
                        ctx.message(device, format!("[WARNING] Saved settings not loaded: {e}"));
                    }
                }
                Some(false) => {
                    self.device.disconnect(ctx);
                    for p in ctx.names(device) {
                        if !["CONNECTION", "DRIVER_INFO", "CONFIG_PROCESS"].contains(&p.as_str()) {
                            ctx.delete(device, &p);
                        }
                    }
                }
                None => {}
            },
            "CONFIG_PROCESS" => {
                if self.connected(ctx) {
                    self.configure(ctx, values);
                }
            }
            _ => self.device.write(ctx, property, values),
        }
    }

    fn snoop(&mut self, ctx: &mut Ctx, property: &Property) {
        if self.connected(ctx) {
            self.device.snoop(ctx, property);
        }
    }

    fn snoop_gone(&mut self, ctx: &mut Ctx, device: &str, property: &str) {
        self.device.snoop_gone(ctx, device, property);
    }

    fn tick(&mut self, ctx: &mut Ctx, dt: f64) {
        if self.connected(ctx) {
            self.device.tick(ctx, dt);
        }
    }
}

/// Run a single-device driver until the server stops it.
pub fn run_device(device: impl Device) -> Result<(), Error> {
    run(Simple::new(device))
}
