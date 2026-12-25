//! INDI XML protocol 1.7: reading the element stream and writing server messages (SDD 4.2).

mod stream;

pub use stream::{Element, XmlStream};

use quantum_model::{Kind, Perm, Property, Rule, Value, Values};
use std::fmt::Write;

/// Escape for element text or a double-quoted attribute, dropping characters XML 1.0 forbids.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if c < ' ' => {}
            c => out.push(c),
        }
    }
    out
}

fn perm(p: Perm) -> &'static str {
    match p {
        Perm::ReadOnly => "ro",
        Perm::WriteOnly => "wo",
        Perm::ReadWrite => "rw",
    }
}

fn rule(r: Rule) -> &'static str {
    match r {
        Rule::OneOfMany => "OneOfMany",
        Rule::AtMostOne => "AtMostOne",
        Rule::AnyOfMany => "AnyOfMany",
    }
}

fn switch(on: bool) -> &'static str {
    if on { "On" } else { "Off" }
}

fn vector_type(k: &Kind) -> &'static str {
    match k {
        Kind::Text(_) => "Text",
        Kind::Number(_) => "Number",
        Kind::Switch { .. } => "Switch",
        Kind::Blob(_) => "BLOB",
        Kind::Light(_) => "Light",
    }
}

pub fn def_xml(p: &Property, timestamp: &str) -> String {
    let t = vector_type(&p.kind);
    let mut x = format!(
        "<def{t}Vector device=\"{}\" name=\"{}\" label=\"{}\" group=\"{}\" state=\"{}\" timestamp=\"{timestamp}\"",
        escape(&p.device), escape(&p.name), escape(&p.label), escape(&p.group), p.state.as_str()
    );
    // Lights have no permission or timeout.
    if !matches!(p.kind, Kind::Light(_)) {
        let _ = write!(x, " perm=\"{}\" timeout=\"{}\"", perm(p.perm), p.timeout);
    }
    if let Kind::Switch { rule: r, .. } = &p.kind {
        let _ = write!(x, " rule=\"{}\"", rule(*r));
    }
    x.push('>');
    match &p.kind {
        Kind::Text(es) => es.iter().for_each(|e| {
            let _ = write!(x, "<defText name=\"{}\" label=\"{}\">{}</defText>", escape(&e.name), escape(&e.label), escape(&e.value));
        }),
        Kind::Number(es) => es.iter().for_each(|e| {
            let _ = write!(
                x, "<defNumber name=\"{}\" label=\"{}\" format=\"{}\" min=\"{}\" max=\"{}\" step=\"{}\">{}</defNumber>",
                escape(&e.name), escape(&e.label), escape(&e.format), e.min, e.max, e.step, e.value
            );
        }),
        Kind::Switch { elements, .. } => elements.iter().for_each(|e| {
            let _ = write!(x, "<defSwitch name=\"{}\" label=\"{}\">{}</defSwitch>", escape(&e.name), escape(&e.label), switch(e.on));
        }),
        Kind::Blob(es) => es.iter().for_each(|e| {
            let _ = write!(x, "<defBLOB name=\"{}\" label=\"{}\"/>", escape(&e.name), escape(&e.label));
        }),
        Kind::Light(es) => es.iter().for_each(|e| {
            let _ = write!(x, "<defLight name=\"{}\" label=\"{}\">{}</defLight>", escape(&e.name), escape(&e.label), e.state.as_str());
        }),
    }
    let _ = writeln!(x, "</def{t}Vector>");
    x
}

/// Current values of a (non-BLOB) property.
pub fn set_xml(p: &Property, timestamp: &str) -> String {
    let t = vector_type(&p.kind);
    let mut x = format!(
        "<set{t}Vector device=\"{}\" name=\"{}\" state=\"{}\" timeout=\"{}\" timestamp=\"{timestamp}\">",
        escape(&p.device), escape(&p.name), p.state.as_str(), p.timeout
    );
    for (name, value) in p.values() {
        let v = match value {
            Value::Number(n) => n.to_string(),
            Value::Switch(on) => switch(on).to_string(),
            Value::Text(s) => escape(&s),
        };
        let _ = write!(x, "<one{t} name=\"{}\">{v}</one{t}>", escape(&name));
    }
    let _ = writeln!(x, "</set{t}Vector>");
    x
}

pub fn del_xml(device: &str, name: Option<&str>, timestamp: &str) -> String {
    let name = name.map(|n| format!(" name=\"{}\"", escape(n))).unwrap_or_default();
    format!("<delProperty device=\"{}\"{name} timestamp=\"{timestamp}\"/>\n", escape(device))
}

pub fn message_xml(device: &str, text: &str, timestamp: &str) -> String {
    format!("<message device=\"{}\" timestamp=\"{timestamp}\" message=\"{}\"/>\n", escape(device), escape(text))
}

/// Parse a number, including the sexagesimal forms INDI allows (`-12:30:00`, `12 30`).
pub fn parse_number(s: &str) -> Option<f64> {
    let s = s.trim();
    let negative = s.starts_with('-');
    let mut total = 0.0;
    let mut scale = 1.0;
    let mut parts = 0;
    for part in s.trim_start_matches(['-', '+']).split([':', ';', ' ']).filter(|p| !p.is_empty()) {
        let v: f64 = part.parse().ok()?;
        if parts == 3 || v < 0.0 {
            return None;
        }
        total += v / scale;
        scale *= 60.0;
        parts += 1;
    }
    (parts > 0 && total.is_finite()).then_some(if negative { -total } else { total })
}

/// Decode a client's `new…Vector` into device, property name and values.
pub fn parse_new(e: &Element) -> Option<(String, String, Values)> {
    let kind = e.tag.strip_prefix("new")?.strip_suffix("Vector")?;
    let device = e.attr("device")?.to_string();
    let name = e.attr("name")?.to_string();
    let mut values = Vec::new();
    for child in e.children.iter().filter(|c| c.tag.strip_prefix("one") == Some(kind)) {
        let value = match kind {
            "Number" => Value::Number(parse_number(&child.text)?),
            "Switch" => Value::Switch(match child.text.trim() {
                "On" => true,
                "Off" => false,
                _ => return None,
            }),
            "Text" => Value::Text(child.text.trim().to_string()),
            _ => return None,
        };
        values.push((child.attr("name")?.to_string(), value));
    }
    Some((device, name, values))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(parse_number(" -12:30:00 "), Some(-12.5));
        assert_eq!(parse_number("-0:30"), Some(-0.5));
        assert_eq!(parse_number("2.5e1"), Some(25.0));
        assert_eq!(parse_number("nan"), None);
        assert_eq!(parse_number("x"), None);
    }

    #[tokio::test]
    async fn reads_consecutive_elements_with_entities() {
        let input = b"<getProperties version='1.7'/>\n<newTextVector device=\"A &amp; B\" name='T'><oneText name='X'>\n a&lt;b&#65;\n</oneText></newTextVector>";
        let mut s = XmlStream::new(&input[..], 1024);
        assert_eq!(s.next().await.unwrap().unwrap().tag, "getProperties");
        let (device, name, values) = parse_new(&s.next().await.unwrap().unwrap()).unwrap();
        assert_eq!((device.as_str(), name.as_str()), ("A & B", "T"));
        assert_eq!(values, vec![("X".to_string(), Value::Text("a<bA".into()))]);
        assert!(s.next().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn limits_size_and_depth() {
        let big = format!("<a>{}</a>", "x".repeat(5000));
        assert!(XmlStream::new(big.as_bytes(), 1024).next().await.is_err());
        let deep = "<a>".repeat(50);
        assert!(XmlStream::new(deep.as_bytes(), 1024).next().await.is_err());
        assert!(XmlStream::new(&b"<a></b>"[..], 1024).next().await.is_err());
    }

    #[test]
    fn output_is_escaped() {
        let p = Property::text("A<\"", "T", Perm::ReadWrite, &[("X", "&\u{1}y")]);
        let x = def_xml(&p, "t");
        assert!(x.contains("device=\"A&lt;&quot;\"") && x.contains(">&amp;y<"));
    }
}
