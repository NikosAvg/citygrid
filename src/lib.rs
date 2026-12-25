//! City Grid's engine: one thread per feed keeps the latest answer, and the
//! page asks for all of it at once.

mod demo;
pub mod feeds;
pub mod power;

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const PAGE: &str = include_str!("../assets/index.html");
const LAND: &str = include_str!("../assets/land.json");

/// Seconds between requests. OpenSky allows 400 credits a day without an
/// account and this box costs 2, so flights are asked for every 8 minutes.
const EVERY: [(&str, u64); 4] = [("quakes", 60), ("flights", 480), ("weather", 900), ("power", 3600)];

#[derive(Default, Clone)]
struct Feed {
    data: Value,
    /// When `data` was fetched, in seconds since 1970. Zero means never.
    at: u64,
    error: Option<String>,
}

#[derive(Clone)]
pub struct Engine {
    feeds: Arc<Mutex<BTreeMap<&'static str, Feed>>>,
    last_look: Arc<AtomicU64>,
    demo: bool,
}

pub struct Options {
    /// Where the last answers are kept, so a restart shows something at once.
    pub data: PathBuf,
    pub demo: bool,
}

pub struct Answer {
    pub status: u16,
    pub kind: &'static str,
    pub body: Vec<u8>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Year-month-day in UTC for a count of days since 1970.
fn date(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

struct Failed {
    message: String,
    wait: Option<u64>,
}

impl From<String> for Failed {
    fn from(message: String) -> Self {
        Failed { message, wait: None }
    }
}

fn get(agent: &ureq::Agent, url: &str) -> Result<Vec<u8>, Failed> {
    let response = agent.get(url).call().map_err(|e| match e {
        ureq::Error::Status(429, r) => Failed {
            message: "daily limit reached, waiting".into(),
            wait: r.header("X-Rate-Limit-Retry-After-Seconds").or_else(|| r.header("Retry-After")).and_then(|v| v.parse().ok()),
        },
        ureq::Error::Status(code, _) => Failed::from(format!("the source answered {code}")),
        ureq::Error::Transport(t) => Failed::from(format!("could not connect: {}", t.kind())),
    })?;
    let mut body = Vec::new();
    // No feed here is anywhere near this large.
    response
        .into_reader()
        .take(8 << 20)
        .read_to_end(&mut body)
        .map_err(|e| Failed::from(format!("download cut off: {e}")))?;
    Ok(body)
}

fn fetch(agent: &ureq::Agent, name: &str) -> Result<Value, Failed> {
    let text = |url: &str| get(agent, url).map(|b| String::from_utf8_lossy(&b).into_owned());
    Ok(match name {
        "quakes" => feeds::quakes(&text(&feeds::quake_url())?)?,
        "flights" => feeds::flights(&text(&feeds::flight_url())?)?,
        "weather" => feeds::weather(&text(&feeds::weather_url())?)?,
        _ => {
            let today = (now() / 86_400) as i64;
            let (file, day) = power::newest(&text(&power::list_url(&date(today - 5), &date(today)))?)?;
            power::read(get(agent, &file)?, &day)?
        }
    })
}

impl Engine {
    pub fn start(options: Options) -> Engine {
        let engine = Engine {
            feeds: Default::default(),
            last_look: Arc::new(AtomicU64::new(now())),
            demo: options.demo,
        };
        if options.demo {
            let mut feeds = engine.feeds.lock().unwrap();
            for (name, data) in demo::all(now()) {
                feeds.insert(name, Feed { data, at: now(), error: None });
            }
            drop(feeds);
            return engine;
        }
        let _ = std::fs::create_dir_all(&options.data);
        for (name, every) in EVERY {
            let engine = engine.clone();
            let cache = options.data.join(format!("{name}.json"));
            std::thread::spawn(move || engine.run(name, every, cache));
        }
        engine
    }

    fn run(&self, name: &'static str, every: u64, cache: PathBuf) {
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(30))
            .user_agent(concat!("citygrid/", env!("CARGO_PKG_VERSION")))
            .build();
        let mut next = 0;
        if let Some(saved) = std::fs::read(&cache).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
            let at = saved["at"].as_u64().unwrap_or(0);
            // Restarting the app must not spend the daily flight allowance again.
            next = at + every;
            self.feeds.lock().unwrap().insert(name, Feed { data: saved["data"].clone(), at, error: None });
        }
        loop {
            // Flights cost credits, so they are only fetched while someone is looking.
            let watched = name != "flights" || now().saturating_sub(self.last_look.load(Ordering::Relaxed)) < 120;
            if now() >= next && watched {
                next = now() + every;
                match fetch(&agent, name) {
                    Ok(data) => {
                        let at = now();
                        let _ = std::fs::write(&cache, json!({ "at": at, "data": data }).to_string());
                        self.feeds.lock().unwrap().insert(name, Feed { data, at, error: None });
                    }
                    Err(failed) => {
                        next = now() + failed.wait.unwrap_or(every.min(300));
                        self.feeds.lock().unwrap().entry(name).or_default().error = Some(failed.message);
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    }

    fn state(&self) -> Value {
        let feeds = self.feeds.lock().unwrap();
        let mut out = serde_json::Map::new();
        for (name, every) in EVERY {
            let feed = feeds.get(name).cloned().unwrap_or_default();
            out.insert(name.into(), json!({ "data": feed.data, "at": feed.at, "error": feed.error, "every": every }));
        }
        out.insert("now".into(), json!(now()));
        out.insert("demo".into(), json!(self.demo));
        Value::Object(out)
    }

    pub fn handle(&self, url: &str) -> Answer {
        let path = url.split('?').next().unwrap_or("/");
        let (status, kind, body) = match path {
            "/" | "/index.html" => (200, "text/html; charset=utf-8", PAGE.as_bytes().to_vec()),
            "/land.json" => (200, "application/json", LAND.as_bytes().to_vec()),
            "/api/state" => {
                self.last_look.store(now(), Ordering::Relaxed);
                (200, "application/json", self.state().to_string().into_bytes())
            }
            _ => (404, "text/plain", b"not found".to_vec()),
        };
        Answer { status, kind, body }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_come_out_right() {
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(20_812), "2026-12-25");
        assert_eq!(date(19_782), "2024-02-29");
    }

    #[test]
    fn demo_serves_every_layer() {
        let engine = Engine::start(Options { data: PathBuf::new(), demo: true });
        let state: Value = serde_json::from_slice(&engine.handle("/api/state").body).unwrap();
        for (name, _) in EVERY {
            assert!(state[name]["at"].as_u64().unwrap() > 0, "{name}");
        }
        assert_eq!(engine.handle("/nope").status, 404);
    }
}
