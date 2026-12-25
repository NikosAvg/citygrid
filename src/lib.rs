//! City Grid's engine: one thread per feed keeps the latest answer, and the
//! page asks for all of it at once.

pub mod area;
mod demo;
pub mod feeds;
pub mod power;
pub mod ships;

use area::{Area, GREECE};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const PAGE: &str = include_str!("../assets/index.html");
const LAND: &str = include_str!("../assets/land.json");

/// Seconds between requests. OpenSky allows 400 credits a day without an
/// account and this box costs 2, so flights are asked for every 8 minutes.
const EVERY: [(&str, u64); 5] = [("quakes", 60), ("flights", 480), ("weather", 900), ("power", 3600), ("fires", 900)];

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
    /// Where the keys and cached answers live.
    home: Arc<PathBuf>,
    /// Set when the NASA key changes, to fetch without waiting.
    new_key: Arc<AtomicBool>,
    fleet: Arc<Mutex<ships::Fleet>>,
    /// What the feeds are asked about; follows the map.
    area: Arc<Mutex<Area>>,
}

fn firms_key(home: &std::path::Path) -> Option<String> {
    let saved: Value = serde_json::from_slice(&std::fs::read(home.join("keys.json")).ok()?).ok()?;
    saved["firms"].as_str().map(str::to_owned)
}

/// Writes a file only its owner can read.
fn write_private(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    open.open(path)?.write_all(text.as_bytes())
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

fn fetch(agent: &ureq::Agent, name: &str, home: &std::path::Path, area: Area) -> Result<Value, Failed> {
    let text = |url: &str| get(agent, url).map(|b| String::from_utf8_lossy(&b).into_owned());
    Ok(match name {
        "quakes" => {
            let mut list = feeds::quakes(&text(&feeds::quake_url(area))?)?;
            // Alerts are about Greece, wherever the map happens to be.
            if !area.contains(&GREECE) {
                let home = feeds::quakes(&text(&feeds::quake_url(GREECE))?)?;
                feeds::merge(&mut list, home);
            }
            list
        }
        "flights" => feeds::flights(&text(&feeds::flight_url(area))?)?,
        "weather" => {
            let places = feeds::places(area);
            feeds::weather(&text(&feeds::weather_url(&places))?, &places)?
        }
        "fires" => {
            let key = firms_key(home).ok_or_else(|| "needs a free NASA key (press KEYS)".to_string())?;
            feeds::fires(&text(&feeds::fire_url(&key, area))?)?
        }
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
            home: Arc::new(options.data.clone()),
            new_key: Default::default(),
            fleet: Default::default(),
            area: Arc::new(Mutex::new(GREECE)),
        };
        if options.demo {
            let mut feeds = engine.feeds.lock().unwrap();
            for (name, data) in demo::all(now()) {
                feeds.insert(name, Feed { data, at: now(), error: None });
            }
            drop(feeds);
            let mut fleet = engine.fleet.lock().unwrap();
            for frame in demo::ships() {
                fleet.take(&frame, now());
            }
            drop(fleet);
            return engine;
        }
        let _ = std::fs::create_dir_all(&options.data);
        for (name, every) in EVERY {
            let engine = engine.clone();
            let cache = options.data.join(format!("{name}.json"));
            std::thread::spawn(move || engine.run(name, every, cache));
        }
        let sailing = engine.clone();
        std::thread::spawn(move || sailing.sail());
        engine
    }

    fn run(&self, name: &'static str, every: u64, cache: PathBuf) {
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(30))
            .user_agent(concat!("citygrid/", env!("CARGO_PKG_VERSION")))
            .build();
        let mut next = 0;
        let mut asked = 0;
        let mut served = GREECE;
        // The soonest a moved map may cause a new request.
        let gap = if name == "flights" { 60 } else { 8 };
        if let Some(saved) = std::fs::read(&cache).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
            let at = saved["at"].as_u64().unwrap_or(0);
            // Restarting the app must not spend the daily flight allowance again.
            next = at + every;
            asked = at;
            self.feeds.lock().unwrap().insert(name, Feed { data: saved["data"].clone(), at, error: None });
        }
        loop {
            if name == "fires" && self.new_key.swap(false, Ordering::Relaxed) {
                next = 0;
                if firms_key(&self.home).is_none() {
                    let _ = std::fs::remove_file(&cache);
                    self.feeds.lock().unwrap().remove(name);
                }
            }
            let area = *self.area.lock().unwrap();
            if area != served && name != "power" {
                served = area;
                next = asked + gap;
            }
            // Flights cost credits, so they are only fetched while someone is looking.
            let watched = name != "flights" || now().saturating_sub(self.last_look.load(Ordering::Relaxed)) < 120;
            if now() >= next && watched {
                asked = now();
                // A bigger area costs more OpenSky credits, so wait longer.
                let every = if name == "flights" { every * area.flight_credits().max(2) / 2 } else { every };
                next = asked + every;
                match fetch(&agent, name, &self.home, area) {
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

    fn watched(&self) -> bool {
        now().saturating_sub(self.last_look.load(Ordering::Relaxed)) < 120
    }

    fn ship_error(&self, message: Option<String>) {
        self.feeds.lock().unwrap().entry("ships").or_default().error = message;
    }

    /// Holds the ship stream open while someone is looking.
    fn sail(&self) {
        let mut wait = 5;
        loop {
            if !self.watched() {
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
            match self.listen() {
                Ok(()) => wait = 5,
                Err(message) => {
                    self.ship_error(Some(message));
                    std::thread::sleep(Duration::from_secs(wait));
                    wait = (wait * 2).min(300);
                }
            }
        }
    }

    fn take(&self, frame: &str) -> ships::Took {
        self.fleet.lock().unwrap().take(frame, now())
    }

    fn listen(&self) -> Result<(), String> {
        use tungstenite::{stream::MaybeTlsStream, Error, Message};
        let (mut socket, _) = tungstenite::connect(ships::URL).map_err(|e| format!("could not connect: {e}"))?;
        // Wake up now and then even if the sea is silent.
        let timeout = Some(Duration::from_secs(20));
        match socket.get_ref() {
            MaybeTlsStream::Plain(s) => s.set_read_timeout(timeout),
            MaybeTlsStream::Rustls(s) => s.sock.set_read_timeout(timeout),
            _ => Ok(()),
        }
        .map_err(|e| e.to_string())?;
        let mut served: Option<Area> = None;
        while self.watched() {
            let area = *self.area.lock().unwrap();
            if served != Some(area) {
                socket.send(Message::text(ships::subscribe(area))).map_err(|e| format!("could not subscribe: {e}"))?;
                served = Some(area);
            }
            match socket.read() {
                Ok(Message::Text(frame)) => match self.take(&frame) {
                    ships::Took::Position => {
                        let mut feeds = self.feeds.lock().unwrap();
                        let feed = feeds.entry("ships").or_default();
                        feed.at = now();
                        feed.error = None;
                    }
                    ships::Took::Refused(why) => return Err(why),
                    ships::Took::Other => {}
                },
                Ok(Message::Close(_)) => return Err("the stream closed the connection".into()),
                Ok(_) => {}
                Err(Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                    socket.send(Message::Ping(Default::default())).map_err(|e| format!("connection lost: {e}"))?;
                }
                Err(e) => return Err(format!("connection lost: {e}")),
            }
        }
        let _ = socket.close(None);
        Ok(())
    }

    /// Saves or (with an empty text) removes the NASA key.
    pub fn post(&self, url: &str, body: &[u8]) -> Answer {
        let answer = |status, text: &str| Answer { status, kind: "text/plain", body: text.as_bytes().to_vec() };
        if url.split('?').next() != Some("/api/keys") {
            return answer(404, "not found");
        }
        if self.demo {
            return answer(400, "keys are not saved in demo mode");
        }
        let Ok(value) = serde_json::from_slice::<Value>(body) else { return answer(400, "unreadable request") };
        let key = value["firms"].as_str().unwrap_or("").trim();
        if key.len() > 64 || !key.chars().all(|c| c.is_ascii_alphanumeric()) {
            return answer(400, "a NASA key is only letters and digits");
        }
        let _ = std::fs::create_dir_all(&*self.home);
        let saved = if key.is_empty() { json!({}) } else { json!({ "firms": key }) };
        if write_private(&self.home.join("keys.json"), &saved.to_string()).is_err() {
            return answer(500, "could not save the key");
        }
        self.new_key.store(true, Ordering::Relaxed);
        answer(200, "saved")
    }

    fn state(&self) -> Value {
        let feeds = self.feeds.lock().unwrap();
        let mut out = serde_json::Map::new();
        for (name, every) in EVERY {
            let feed = feeds.get(name).cloned().unwrap_or_default();
            out.insert(name.into(), json!({ "data": feed.data, "at": feed.at, "error": feed.error, "every": every }));
        }
        let ships = feeds.get("ships").cloned().unwrap_or_default();
        let list = self.fleet.lock().map(|mut f| f.list(now())).unwrap_or_default();
        out.insert("ships".into(), json!({ "data": list, "at": ships.at, "error": ships.error }));
        out.insert("has_firms_key".into(), json!(firms_key(&self.home).is_some()));
        let a = *self.area.lock().unwrap();
        out.insert("area".into(), json!([a.south, a.west, a.north, a.east]));
        out.insert("now".into(), json!(now()));
        out.insert("demo".into(), json!(self.demo));
        Value::Object(out)
    }

    fn look_at(&self, view: Area) {
        let mut area = self.area.lock().unwrap();
        if let Some(next) = area.follow(view) {
            *area = next;
        }
    }

    pub fn handle(&self, url: &str) -> Answer {
        let (path, query) = url.split_once('?').unwrap_or((url, ""));
        let (status, kind, body) = match path {
            "/" | "/index.html" => (200, "text/html; charset=utf-8", PAGE.as_bytes().to_vec()),
            "/land.json" => (200, "application/json", LAND.as_bytes().to_vec()),
            "/api/state" => {
                if let Some(view) = query.strip_prefix("area=").and_then(Area::parse) {
                    self.look_at(view);
                }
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
    fn saves_and_removes_the_key_without_giving_it_back() {
        let home = std::env::temp_dir().join(format!("citygrid-test-{}", std::process::id()));
        let mut engine = Engine::start(Options { data: home.clone(), demo: true });
        engine.demo = false;
        assert_eq!(engine.post("/api/keys", br#"{"firms":"../etc"}"#).status, 400);
        assert_eq!(engine.post("/api/keys", br#"{"firms":"abc123SECRET"}"#).status, 200);
        assert_eq!(firms_key(&home).as_deref(), Some("abc123SECRET"));
        let page = String::from_utf8(engine.handle("/api/state").body).unwrap();
        assert!(page.contains("\"has_firms_key\":true") && !page.contains("SECRET"));
        assert_eq!(engine.post("/api/keys", br#"{"firms":""}"#).status, 200);
        assert!(firms_key(&home).is_none());
        let _ = std::fs::remove_dir_all(home);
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
