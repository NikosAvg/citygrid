//! Made-up data, for trying the screen without a connection.

use crate::feeds::CITIES;
use serde_json::{json, Value};

pub fn ships() -> Vec<String> {
    (0..45)
        .map(|i| {
            let f = f64::from(i);
            let (lat, lon) = [(37.7, 23.5), (39.7, 19.8), (35.6, 25.0), (40.3, 23.6), (38.3, 21.2)][i as usize % 5];
            json!({"type": "event", "mmsi": 239_000_000 + i, "msg_type": "PositionReport",
                   "lat": lat + (f * 0.37) % 0.5 - 0.25, "lon": lon + (f * 0.53) % 0.8 - 0.4,
                   "source": "demo", "message": {"Sog": (f * 3.0) % 20.0, "Cog": (f * 71.0) % 360.0, "Name": format!("DEMO SHIP {i}")}})
            .to_string()
        })
        .collect()
}

/// Six hours of recordings, each step a little behind the live positions.
pub fn history(engine: &crate::Engine, now: u64) {
    let live: Value = serde_json::from_slice(&engine.handle("/api/state").body).unwrap_or_default();
    let shift = |list: &Value, back: f64, heading: &str| {
        let mut list = list.clone();
        for item in list.as_array_mut().into_iter().flatten() {
            let a = item[heading].as_f64().unwrap_or(0.0).to_radians();
            let (lat, lon) = (item["lat"].as_f64().unwrap_or(0.0), item["lon"].as_f64().unwrap_or(0.0));
            item["lat"] = json!(lat - a.cos() * back);
            item["lon"] = json!(lon - a.sin() * back);
        }
        list
    };
    let mut record = engine.history.lock().unwrap();
    for step in (0..=36u64).rev() {
        let back = step as f64 * 0.04;
        record.record(now - step * 600, &shift(&live["flights"]["data"], back, "track"), &shift(&live["ships"]["data"], back / 4.0, "course"));
    }
}

pub fn all(now: u64) -> [(&'static str, Value); 7] {
    let sea: Vec<Value> = crate::extra::sea_points(crate::area::GREECE)
        .iter()
        .enumerate()
        .map(|(i, p)| json!({"lat": p.1, "lon": p.2, "wave_height": 0.3 + (i % 7) as f64 * 0.35, "wave_direction": (i * 37) % 360, "wave_period": 4 + i % 4, "sea_surface_temperature": 16}))
        .collect();
    let air: Vec<Value> = CITIES
        .iter()
        .enumerate()
        .map(|(i, (name, lat, lon))| json!({"name": name, "lat": lat, "lon": lon, "european_aqi": 12 + (i * 17) % 80, "pm2_5": 6, "pm10": 11}))
        .collect();
    let iso = |ago: u64| {
        let t = now - ago;
        format!("{}T{:02}:{:02}:{:02}Z", crate::date((t / 86_400) as i64), t / 3600 % 24, t / 60 % 60, t % 60)
    };
    let quakes: Vec<Value> = [
        (120, 38.21, 20.62, 4.3, 9, "GREECE"),
        (1500, 35.12, 26.31, 3.2, 22, "CRETE, GREECE"),
        (4100, 39.05, 23.42, 2.1, 5, "AEGEAN SEA"),
        (9000, 36.44, 25.46, 2.6, 140, "DODECANESE ISLANDS, GREECE"),
        (20000, 40.71, 23.11, 1.8, 7, "GREECE"),
        (41000, 37.62, 21.14, 2.9, 14, "SOUTHERN GREECE"),
    ]
    .iter()
    .enumerate()
    .map(|(i, q)| json!({"id": i, "time": iso(q.0), "lat": q.1, "lon": q.2, "mag": q.3, "depth": q.4, "place": q.5}))
    .collect();
    let flights: Vec<Value> = (0..28)
        .map(|i| {
            let f = i as f64;
            json!({"id": i, "call": format!("DEMO{:02}", i), "country": "Demo",
                   "lon": 20.0 + (f * 3.7) % 8.5, "lat": 35.2 + (f * 2.3) % 6.0,
                   "alt": 2000.0 + (f * 1700.0) % 10000.0, "speed": 210.0,
                   "track": (f * 67.0) % 360.0, "seen": now})
        })
        .collect();
    let weather: Vec<Value> = CITIES
        .iter()
        .enumerate()
        .map(|(i, (name, lat, lon))| {
            json!({"name": name, "lat": lat, "lon": lon, "temp": 8 + (i * 5) % 11,
                   "wind": 6 + (i * 13) % 44, "dir": (i * 47) % 360, "code": ([0, 2, 3, 61][i % 4])})
        })
        .collect();
    let hours: Vec<f64> = [46, 43, 41, 40, 40, 42, 48, 56, 61, 60, 57, 55, 54, 53, 52, 54, 60, 70, 73, 71, 66, 60, 54, 49]
        .iter()
        .map(|h| f64::from(*h) * 100.0)
        .collect();
    let fires = json!([
        {"lat": 38.62, "lon": 23.55, "time": iso(5400), "confidence": "n", "power": 6.1},
        {"lat": 38.64, "lon": 23.57, "time": iso(5400), "confidence": "h", "power": 14.0},
        {"lat": 37.45, "lon": 22.05, "time": iso(30000), "confidence": "n", "power": 2.3}
    ]);
    [
        ("sea", Value::Array(sea)),
        ("air", Value::Array(air)),
        ("fires", fires),
        ("quakes", Value::Array(quakes)),
        ("flights", Value::Array(flights)),
        ("weather", Value::Array(weather)),
        ("power", json!({"day": "demo day", "label": "Demo load", "hours": hours})),
    ]
}
