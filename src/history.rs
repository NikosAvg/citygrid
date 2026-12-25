//! The last day of planes and ships, so the map can be played back. Quakes and
//! fires carry their own times and need no recording.

use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::Write;
use std::path::PathBuf;

const KEEP: u64 = 24 * 3600;
/// Roughly the most text held, so a busy sea cannot fill the memory.
const MOST_BYTES: usize = 48 << 20;
/// How old a recording may be and still stand for a moment.
const NEAR: u64 = 20 * 60;

struct Frame {
    at: u64,
    /// `{"t":…,"f":[…],"s":[…]}` as one line.
    line: String,
}

#[derive(Default)]
pub struct History {
    frames: VecDeque<Frame>,
    bytes: usize,
    file: Option<PathBuf>,
}

fn round(v: &Value) -> Value {
    v.as_f64().map_or(Value::Null, |n| json!((n * 1000.0).round() / 1000.0))
}

/// Planes as [id, call, lat, lon, track, altitude, speed].
fn planes(list: &Value) -> Vec<Value> {
    let items = list.as_array().map(Vec::as_slice).unwrap_or_default();
    items.iter().map(|p| json!([p["id"], p["call"], round(&p["lat"]), round(&p["lon"]), p["track"], p["alt"], p["speed"]])).collect()
}

/// Ships as [id, name, lat, lon, course, speed].
fn boats(list: &Value) -> Vec<Value> {
    let items = list.as_array().map(Vec::as_slice).unwrap_or_default();
    items.iter().map(|s| json!([s["id"], s["name"], round(&s["lat"]), round(&s["lon"]), s["course"], s["speed"]])).collect()
}

impl History {
    /// Reads what an earlier run saved and drops what is too old.
    pub fn open(file: PathBuf, now: u64) -> History {
        let mut history = History::default();
        if let Ok(text) = std::fs::read_to_string(&file) {
            for line in text.lines() {
                let at = serde_json::from_str::<Value>(line).ok().and_then(|v| v["t"].as_u64());
                if let Some(at) = at {
                    history.push(at, line.to_string());
                }
            }
        }
        history.trim(now);
        let kept: String = history.frames.iter().map(|f| format!("{}\n", f.line)).collect();
        let _ = std::fs::write(&file, kept);
        history.file = Some(file);
        history
    }

    fn push(&mut self, at: u64, line: String) {
        self.bytes += line.len();
        self.frames.push_back(Frame { at, line });
    }

    fn trim(&mut self, now: u64) {
        while self.frames.front().is_some_and(|f| now.saturating_sub(f.at) > KEEP) || self.bytes > MOST_BYTES {
            let Some(old) = self.frames.pop_front() else { break };
            self.bytes -= old.line.len();
        }
    }

    /// `flights` and `ships` are the lists as the page gets them.
    pub fn record(&mut self, at: u64, flights: &Value, ships: &Value) {
        let (f, s) = (planes(flights), boats(ships));
        if f.is_empty() && s.is_empty() {
            return;
        }
        let line = json!({ "t": at, "f": f, "s": s }).to_string();
        if let Some(file) = &self.file {
            if let Ok(mut out) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
                let _ = writeln!(out, "{line}");
            }
        }
        self.push(at, line);
        self.trim(at);
    }

    /// The time of the oldest recording.
    pub fn since(&self) -> Option<u64> {
        self.frames.front().map(|f| f.at)
    }

    /// The recording that stands for `at`, or `null`.
    pub fn at(&self, at: u64) -> String {
        self.frames
            .iter()
            .rev()
            .find(|f| f.at <= at)
            .filter(|f| at - f.at <= NEAR)
            .map_or_else(|| "null".into(), |f| f.line.clone())
    }

    /// Where one plane ("f") or ship ("s") has been: [lat, lon] pairs, oldest first.
    pub fn trail(&self, kind: &str, id: &str) -> Value {
        let mut out: Vec<Value> = Vec::new();
        for frame in &self.frames {
            // Skip frames that cannot hold it before paying to read them.
            if !frame.line.contains(id) {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(&frame.line) else { continue };
            let found = v[kind].as_array().and_then(|list| {
                list.iter().find(|i| i[0].as_str().map(str::to_owned).unwrap_or_else(|| i[0].to_string()) == id)
            });
            if let Some(item) = found {
                let point = json!([item[2], item[3]]);
                if out.last() != Some(&point) {
                    out.push(point);
                }
            }
        }
        Value::Array(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ship(lat: f64) -> Value {
        json!([{"id": 239000001, "name": "A", "lat": lat, "lon": 23.0, "course": 90, "speed": 10}])
    }

    #[test]
    fn plays_back_and_draws_a_trail() {
        let mut h = History::default();
        h.record(1000, &json!([]), &ship(37.0));
        h.record(1120, &json!([{"id": "abc", "call": "AEE1", "lat": 38.0, "lon": 24.0}]), &ship(37.01));
        assert!(h.at(999) == "null");
        assert!(h.at(1060).contains("\"t\":1000"));
        assert!(h.at(1120 + NEAR + 1) == "null");
        assert_eq!(h.trail("s", "239000001"), json!([[37.0, 23.0], [37.01, 23.0]]));
        assert_eq!(h.trail("f", "abc"), json!([[38.0, 24.0]]));
        assert_eq!(h.trail("f", "zzz"), json!([]));
        h.record(1000 + KEEP + 60, &json!([]), &ship(37.02));
        assert_eq!(h.since(), Some(1120));
    }

    #[test]
    fn survives_a_restart_and_a_broken_line() {
        let file = std::env::temp_dir().join(format!("citygrid-history-{}", std::process::id()));
        std::fs::write(&file, "{\"t\":10,\"f\":[],\"s\":[]}\nhalf a li").unwrap();
        let h = History::open(file.clone(), 20);
        assert_eq!(h.since(), Some(10));
        assert_eq!(std::fs::read_to_string(&file).unwrap().lines().count(), 1);
        let _ = std::fs::remove_file(file);
    }
}
