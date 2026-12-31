//! The newest log lines, kept in memory for the Session Inspector (and still
//! printed to stderr). Nothing is written to disk.

use std::collections::VecDeque;
use std::io::Write;
use std::sync::{Mutex, MutexGuard};

const KEEP: usize = 300;

static LINES: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

fn lines() -> MutexGuard<'static, VecDeque<String>> {
    LINES.lock().unwrap_or_else(|p| p.into_inner())
}

/// Oldest first.
pub fn recent() -> Vec<String> {
    lines().iter().cloned().collect()
}

/// Where `tracing` writes: one call per event.
pub struct Tee;

impl Write for Tee {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut g = lines();
        for line in String::from_utf8_lossy(buf).lines() {
            if g.len() == KEEP {
                g.pop_front();
            }
            g.push_back(line.trim().to_string());
        }
        drop(g);
        // A windowed app may have no stderr; the lines above are kept anyway.
        let _ = std::io::stderr().write_all(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_the_newest_lines() {
        for i in 0..KEEP + 5 {
            Tee.write_all(format!("line {i}\n").as_bytes()).unwrap();
        }
        let r = recent();
        assert_eq!(r.len(), KEEP);
        assert!(r.iter().any(|l| l == &format!("line {}", KEEP + 4)));
        assert!(!r.iter().any(|l| l == "line 0"));
    }
}
