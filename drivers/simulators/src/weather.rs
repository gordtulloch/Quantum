//! Weather station simulator: values are typed in, so any safety state can be produced.

use quantum_driver::*;

const DEVICE: &str = "Weather Simulator";

/// (control element, parameter, label, min ok, max ok, initial value, critical)
const PARAMETERS: [(&str, &str, f64, f64, f64, bool); 6] = [
    ("Weather", "WEATHER_FORECAST", 0.0, 0.0, 0.0, true),
    ("Temperature", "WEATHER_TEMPERATURE", -10.0, 30.0, 15.0, true),
    ("Humidity", "WEATHER_HUMIDITY", 0.0, 100.0, 40.0, false),
    ("Wind", "WEATHER_WIND_SPEED", 0.0, 20.0, 5.0, true),
    ("Gust", "WEATHER_WIND_GUST", 0.0, 20.0, 8.0, false),
    ("Precip", "WEATHER_RAIN_HOUR", 0.0, 0.0, 0.0, true),
];
/// Share of the range, at each end, that counts as a warning.
const WARN_PERCENT: f64 = 15.0;

/// INDI's rule: outside the range is Alert, near an end of it is Busy.
fn judge(value: f64, min: f64, max: f64, warn: f64) -> State {
    let margin = (max - min) * warn / 100.0;
    if value < min || value > max {
        State::Alert
    } else if margin > 0.0 && ((value < min + margin && min != 0.0) || value > max - margin) {
        State::Busy
    } else {
        State::Ok
    }
}

#[derive(Default)]
pub struct Weather {
    since_update: f64,
}

impl Weather {
    fn update(&mut self, ctx: &mut Ctx) {
        self.since_update = 0.0;
        let overridden = ctx.is_on(DEVICE, "WEATHER_OVERRIDE", "OVERRIDE");
        let mut values = Vec::new();
        let mut lights = Vec::new();
        let mut worst = State::Ok;
        for (control, name, .., critical) in PARAMETERS {
            let value = ctx.number(DEVICE, "WEATHER_CONTROL", control);
            values.push((name, value));
            if critical {
                let limit = |e: &str| ctx.number(DEVICE, name, e);
                let state = judge(value, limit("MIN_OK"), limit("MAX_OK"), limit("PERC_WARN"));
                worst = match (worst, state) {
                    (State::Alert, _) | (_, State::Alert) => State::Alert,
                    (State::Busy, _) | (_, State::Busy) => State::Busy,
                    _ => State::Ok,
                };
                lights.push((name.to_string(), Value::Text(state.as_str().into())));
            }
        }
        ctx.set_numbers(DEVICE, "WEATHER_PARAMETERS", State::Ok, &values);
        let overall = if overridden { State::Ok } else { worst };
        ctx.update(DEVICE, "WEATHER_STATUS", overall, &lights);
        ctx.update(DEVICE, "SAFETY_STATUS", overall, &vec![("SAFETY".into(), Value::Text(overall.as_str().into()))]);
    }
}

impl Device for Weather {
    fn name(&self) -> &'static str {
        DEVICE
    }

    fn exec(&self) -> &'static str {
        "indi_simulator_weather"
    }

    fn interface(&self) -> u32 {
        interface::WEATHER
    }

    fn connect(&mut self, ctx: &mut Ctx) {
        use Perm::{ReadOnly as RO, ReadWrite as RW};
        use Rule::AtMostOne;
        let controls: Vec<_> = PARAMETERS.iter().map(|&(c, _, _, _, v, _)| (c, "%.2f", -1000.0, 2000.0, v)).collect();
        ctx.define(Property::number(DEVICE, "WEATHER_CONTROL", RW, &controls));
        let parameters: Vec<_> = PARAMETERS.iter().map(|&(_, n, _, _, v, _)| (n, "%.2f", -1000.0, 2000.0, v)).collect();
        ctx.define(Property::number(DEVICE, "WEATHER_PARAMETERS", RO, &parameters));
        let critical: Vec<_> = PARAMETERS.iter().filter(|p| p.5).map(|p| (p.1, State::Idle)).collect();
        ctx.define(Property::light(DEVICE, "WEATHER_STATUS", &critical));
        ctx.define(Property::light(DEVICE, "SAFETY_STATUS", &[("SAFETY", State::Idle)]));
        for (_, name, min, max, ..) in PARAMETERS.into_iter().filter(|p| p.5) {
            ctx.define(Property::number(DEVICE, name, RW, &[
                ("MIN_OK", "%.2f", -1e6, 1e6, min), ("MAX_OK", "%.2f", -1e6, 1e6, max),
                ("PERC_WARN", "%.f", 0.0, 100.0, WARN_PERCENT),
            ]));
        }
        ctx.define(Property::number(DEVICE, "WEATHER_UPDATE", RW, &[("PERIOD", "%.f", 0.0, 3600.0, 60.0)]));
        ctx.define(Property::switch(DEVICE, "WEATHER_REFRESH", RW, AtMostOne, &[("REFRESH", false)]));
        ctx.define(Property::switch(DEVICE, "WEATHER_OVERRIDE", RW, Rule::AnyOfMany, &[("OVERRIDE", false)]));
        self.update(ctx);
    }

    fn saved(&self) -> &'static [&'static str] {
        &["WEATHER_UPDATE", "WEATHER_TEMPERATURE", "WEATHER_WIND_SPEED", "WEATHER_RAIN_HOUR", "WEATHER_FORECAST"]
    }

    fn write(&mut self, ctx: &mut Ctx, property: &str, values: &Values) {
        if property == "WEATHER_REFRESH" {
            ctx.set_switches(DEVICE, property, State::Ok, &[("REFRESH", false)]);
        } else {
            ctx.update(DEVICE, property, State::Ok, values);
        }
        self.update(ctx);
    }

    fn tick(&mut self, ctx: &mut Ctx, dt: f64) {
        self.since_update += dt;
        let period = ctx.number(DEVICE, "WEATHER_UPDATE", "PERIOD");
        if period > 0.0 && self.since_update >= period {
            self.update(ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::*;

    #[test]
    fn rain_and_wind_make_the_weather_unsafe() {
        let (mut d, mut ctx) = connect(Weather::default());
        assert_eq!(state(&ctx, DEVICE, "WEATHER_STATUS"), State::Ok);
        write(&mut d, &mut ctx, DEVICE, "WEATHER_CONTROL", &[("Wind", Value::Number(19.0))]);
        assert_eq!(state(&ctx, DEVICE, "WEATHER_STATUS"), State::Busy);
        write(&mut d, &mut ctx, DEVICE, "WEATHER_CONTROL", &[("Precip", Value::Number(1.0))]);
        assert_eq!(state(&ctx, DEVICE, "WEATHER_STATUS"), State::Alert);
        write(&mut d, &mut ctx, DEVICE, "WEATHER_OVERRIDE", &[("OVERRIDE", Value::Switch(true))]);
        assert_eq!(state(&ctx, DEVICE, "WEATHER_STATUS"), State::Ok);
    }
}
