//! Splits a TCP byte stream into top-level XML elements, with size and depth limits.

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, BufReader, ReadBuf};

const MAX_DEPTH: usize = 8;

#[derive(Debug, Clone, Default)]
pub struct Element {
    pub tag: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Element>,
    pub text: String,
}

impl Element {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

/// Fails once more than `limit` bytes have been read without completing an element.
struct Limited<R> {
    inner: R,
    used: usize,
    limit: usize,
}

impl<R: AsyncRead + Unpin> AsyncRead for Limited<R> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        let remaining = self.limit.saturating_sub(self.used);
        if remaining == 0 {
            return Poll::Ready(Err(io::Error::new(io::ErrorKind::InvalidData, "element too large")));
        }
        // Never read past the limit in one go.
        let mut part = buf.take(remaining);
        let r = Pin::new(&mut self.inner).poll_read(cx, &mut part);
        let n = part.filled().len();
        // SAFETY: `part` borrows the unfilled tail of `buf`, and the reader initialised `n` bytes of it.
        unsafe { buf.assume_init(n) };
        buf.advance(n);
        self.used += n;
        r
    }
}

pub struct XmlStream<R> {
    reader: Reader<BufReader<Limited<R>>>,
    buf: Vec<u8>,
}

fn bad(e: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e.to_string())
}

fn start(e: &BytesStart<'_>) -> io::Result<Element> {
    let mut el = Element { tag: e.name().0.to_string(), ..Default::default() };
    for a in e.attributes() {
        let a = a.map_err(bad)?;
        let value = quick_xml::escape::unescape(&a.value).map_err(bad)?.into_owned();
        el.attrs.push((a.key.0.to_string(), value));
    }
    Ok(el)
}

impl<R: AsyncRead + Unpin> XmlStream<R> {
    /// `limit` is the largest top-level element accepted, in bytes (approximate: it includes read-ahead).
    pub fn new(inner: R, limit: usize) -> Self {
        let reader = Reader::from_reader(BufReader::new(Limited { inner, used: 0, limit }));
        XmlStream { reader, buf: Vec::new() }
    }

    /// The next complete top-level element, or `None` at end of stream.
    pub async fn next(&mut self) -> io::Result<Option<Element>> {
        let mut stack: Vec<Element> = Vec::new();
        self.reader.get_mut().get_mut().used = 0;
        loop {
            self.buf.clear();
            let done = match self.reader.read_event_into_async(&mut self.buf).await.map_err(bad)? {
                Event::Start(e) => {
                    if stack.len() >= MAX_DEPTH {
                        return Err(bad("elements nested too deeply"));
                    }
                    stack.push(start(&e)?);
                    None
                }
                Event::Empty(e) => Some(start(&e)?),
                Event::End(_) => Some(stack.pop().ok_or_else(|| bad("unexpected end tag"))?),
                Event::Text(t) => {
                    if let Some(el) = stack.last_mut() {
                        el.text.push_str(&t);
                    }
                    None
                }
                Event::CData(t) => {
                    if let Some(el) = stack.last_mut() {
                        el.text.push_str(&t);
                    }
                    None
                }
                Event::GeneralRef(r) => {
                    // An entity such as &lt; arrives as its own event.
                    let resolved = quick_xml::escape::unescape(&format!("&{};", &*r.into_inner())).map_err(bad)?.into_owned();
                    if let Some(el) = stack.last_mut() {
                        el.text.push_str(&resolved);
                    }
                    None
                }
                Event::Eof => {
                    return if stack.is_empty() { Ok(None) } else { Err(bad("stream ended inside an element")) };
                }
                _ => None,
            };
            if let Some(el) = done {
                match stack.last_mut() {
                    Some(parent) => parent.children.push(el),
                    None => return Ok(Some(el)),
                }
            }
        }
    }
}
