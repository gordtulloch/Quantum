//! Log lines go to standard error and are kept, in a bounded buffer, for the API.

use std::collections::VecDeque;
use std::io::Write;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

const KEEP: usize = 2000;
static LINES: Mutex<VecDeque<(u64, String)>> = Mutex::new(VecDeque::new());
static NEXT: AtomicU64 = AtomicU64::new(1);

/// Write a time-stamped line.
pub fn log(text: impl AsRef<str>) {
    let line = format!("{}: {}", crate::router::timestamp(), text.as_ref());
    // A server started in the background may have nowhere to write; that is not an error.
    let _ = writeln!(std::io::stderr(), "{line}");
    let mut lines = LINES.lock().expect("lock");
    if lines.len() >= KEEP {
        lines.pop_front();
    }
    lines.push_back((NEXT.fetch_add(1, Ordering::Relaxed), line));
}

/// Kept lines numbered above `after`, and the number to ask after next time.
pub fn since(after: u64) -> (u64, Vec<(u64, String)>) {
    let lines = LINES.lock().expect("lock");
    let new: Vec<_> = lines.iter().filter(|(n, _)| *n > after).cloned().collect();
    (new.last().map_or(after, |(n, _)| *n), new)
}
