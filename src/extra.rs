//! Sea and air layers, the look-up for one spot, watched places and the
//! alerts about them.

use crate::area::{Area, GREECE};
use serde_json::{json, Value};
use std::sync::OnceLock;

/// How near a watched place a quake (km) or heat spot (km) must be.
const QUAKE_NEAR: f64 = 100.0;
const FIRE_NEAR: f64 = 30.0;
/// The smallest quake near a watched place that raises an alert.
const QUAKE_NEAR_MAG: f64 = 3.0;

pub fn km(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (la, lb) = (a.0.to_radians(), b.0.to_radians());
    let h = ((lb - la) / 2.0).sin().powi(2) + la.cos() * lb.cos() * ((b.1 - a.1).to_radians() / 2.0).sin().powi(2);
    12_742.0 * h.sqrt().asin()
}

/// Whether a point is inside one of the map's coastlines.
pub fn is_land(lat: f64, lon: f64) -> bool {
    static SHAPES: OnceLock<Vec<Vec<[f64; 2]>>> = OnceLock::new();
    let shapes = SHAPES.get_or_init(|| {
        let all: Vec<Value> = serde_json::from_str(crate::LAND).unwrap_or_default();
        all.iter().filter_map(|s| serde_json::from_value(s["p"].clone()).ok()).collect()
    });
    shapes.iter().any(|ring| {
        let mut inside = false;
        for (i, a) in ring.iter().enumerate() {
            let b = ring[(i + ring.len() - 1) % ring.len()];
            if (a[1] > lat) != (b[1] > lat) && lon < (b[0] - a[0]) * (lat - a[1]) / (b[1] - a[1]) + a[0] {
                inside = !inside;
            }
        }
        inside
    })
}

/// An even grid over the area, keeping only the points at sea.
pub fn sea_points(area: Area) -> Vec<(String, f64, f64)> {
    let at = |low: f64, high: f64, i: u32, of: u32| ((low + (high - low) * (f64::from(i) + 0.5) / f64::from(of)) * 100.0).round() / 100.0;
    (0..8)
        .flat_map(|row| (0..9).map(move |col| (row, col)))
        .map(|(row, col)| (String::new(), at(area.south, area.north, row, 8), at(area.west, area.east, col, 9)))
        .filter(|p| !is_land(p.1, p.2))
        .take(45)
        .collect()
}

fn coordinates(places: &[(String, f64, f64)]) -> String {
    let join = |f: fn(&(String, f64, f64)) -> f64| places.iter().map(|c| f(c).to_string()).collect::<Vec<_>>().join(",");
    format!("latitude={}&longitude={}", join(|c| c.1), join(|c| c.2))
}

pub fn sea_url(places: &[(String, f64, f64)]) -> String {
    format!("https://marine-api.open-meteo.com/v1/marine?{}&current=wave_height,wave_direction,wave_period,sea_surface_temperature&cell_selection=sea", coordinates(places))
}

pub fn air_url(places: &[(String, f64, f64)]) -> String {
    format!("https://air-quality-api.open-meteo.com/v1/air-quality?{}&current=european_aqi,pm2_5,pm10", coordinates(places))
}

/// Open-Meteo sends a list for several points and a lone object for one.
fn answers(body: &str) -> Result<Vec<Value>, String> {
    match serde_json::from_str::<Value>(body).map_err(|e| format!("unreadable answer: {e}"))? {
        Value::Array(list) => Ok(list),
        one if one["current"].is_object() => Ok(vec![one]),
        _ => Err("no readings in the answer".into()),
    }
}

/// Joins each answer to its point, leaving out points with no `needed` value.
pub fn readings(body: &str, places: &[(String, f64, f64)], needed: &str) -> Result<Value, String> {
    let list = answers(body)?;
    Ok(Value::Array(
        places
            .iter()
            .zip(list)
            .filter(|(_, a)| a["current"][needed].is_number())
            .map(|((name, lat, lon), a)| {
                let mut out = a["current"].clone();
                out["name"] = json!(name);
                out["lat"] = json!(lat);
                out["lon"] = json!(lon);
                out
            })
            .collect(),
    ))
}

/// Settings as they are saved: only known fields, within limits.
pub fn settings(input: &Value) -> Value {
    let list = |key: &str, most: usize| -> Vec<Value> {
        input[key]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter_map(|p| {
                let (lat, lon) = (p["lat"].as_f64()?, p["lon"].as_f64()?);
                let name: String = p["name"].as_str()?.trim().chars().take(40).collect();
                let zoom = p["zoom"].as_f64().unwrap_or(1.0).clamp(0.12, 8.0);
                (!name.is_empty() && lat.abs() <= 85.0 && lon.abs() <= 180.0).then(|| json!({"name": name, "lat": lat, "lon": lon, "zoom": zoom}))
            })
            .take(most)
            .collect()
    };
    json!({
        "places": list("places", 5),
        "views": list("views", 8),
        "level": input["level"].as_f64().unwrap_or(4.0).clamp(0.0, 99.0),
        "notify": input["notify"].as_bool().unwrap_or(false),
    })
}

fn places(settings: &Value) -> Vec<(String, f64, f64)> {
    settings["places"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|p| Some((p["name"].as_str()?.to_string(), p["lat"].as_f64()?, p["lon"].as_f64()?)))
        .collect()
}

/// Small boxes to ask about watched places that the other requests miss.
pub fn uncovered(settings: &Value, area: Area) -> Vec<Area> {
    places(settings)
        .into_iter()
        .filter_map(|(_, lat, lon)| Area::parse(&format!("{},{},{},{}", lat - 1.0, lon - 1.3, lat + 1.0, lon + 1.3)))
        .filter(|b| !area.contains(b) && !GREECE.contains(b))
        .collect()
}

pub struct Alert {
    /// The same event always gets the same key, so it is told once.
    pub key: String,
    pub title: String,
    pub body: String,
    pub lat: f64,
    pub lon: f64,
}

/// Seconds since 1970 for "YYYY-MM-DDTHH:MM:SS…Z".
fn seconds(iso: &str) -> Option<i64> {
    let n = |from: usize, to: usize| iso.get(from..to)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let y = y - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    Some(days * 86_400 + n(11, 13)? * 3600 + n(14, 16)? * 60 + n(17, 19)?)
}

/// What in a fresh list of quakes or heat spots is worth telling about.
pub fn alerts(name: &str, list: &Value, settings: &Value, now: u64) -> Vec<Alert> {
    let watched = places(settings);
    let level = settings["level"].as_f64().unwrap_or(4.0);
    let items = list.as_array().map(Vec::as_slice).unwrap_or_default();
    items
        .iter()
        .filter_map(|item| {
            let (lat, lon) = (item["lat"].as_f64()?, item["lon"].as_f64()?);
            let age = now as i64 - seconds(item["time"].as_str()?)?;
            let near = |limit: f64| watched.iter().map(|p| (km((lat, lon), (p.1, p.2)), &p.0)).filter(|p| p.0 <= limit).min_by(|a, b| a.0.total_cmp(&b.0));
            if name == "quakes" {
                let mag = item["mag"].as_f64()?;
                let near = near(QUAKE_NEAR).filter(|_| mag >= QUAKE_NEAR_MAG);
                let greek = (GREECE.south..=GREECE.north).contains(&lat) && (GREECE.west..=GREECE.east).contains(&lon) && mag >= level;
                if age >= 1800 || (near.is_none() && !greek) {
                    return None;
                }
                let place = item["place"].as_str().unwrap_or("");
                let body = match near {
                    Some((d, who)) => format!("{place} · {d:.0} km from {who}"),
                    None => place.to_string(),
                };
                Some(Alert { key: format!("q{}", item["id"]), title: format!("Earthquake M {mag:.1}"), body, lat, lon })
            } else {
                let (d, who) = near(FIRE_NEAR)?;
                (age < 12 * 3600).then(|| Alert {
                    // One alert a day for each few kilometres.
                    key: format!("h{:.1},{:.1},{}", lat, lon, now / 86_400),
                    title: format!("Heat detected near {who}"),
                    body: format!("{d:.0} km away, seen by satellite {} h ago. It may not be a fire.", age.max(0) / 3600),
                    lat,
                    lon,
                })
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_land_from_sea() {
        assert!(is_land(39.67, 20.85));
        assert!(!is_land(36.0, 18.0));
        let points = sea_points(GREECE);
        assert!(points.len() > 15 && points.iter().all(|p| !is_land(p.1, p.2)));
    }

    #[test]
    fn measures_distance_and_time() {
        assert!((km((37.98, 23.73), (40.64, 22.94)) - 303.0).abs() < 5.0);
        assert_eq!(seconds("1970-01-02T00:00:01Z"), Some(86_401));
        assert_eq!(seconds("2026-12-25T00:00:00.0Z"), Some(20_812 * 86_400));
        assert_eq!(seconds("junk"), None);
    }

    #[test]
    fn alerts_for_greece_and_watched_places_only_when_fresh() {
        let now = 20_812 * 86_400 + 600;
        let set = settings(&json!({"level": 4.0, "places": [{"name": "Home", "lat": 39.62, "lon": 19.92}]}));
        let q = |id: u32, lat: f64, lon: f64, mag: f64, time: &str| json!({"id": id, "lat": lat, "lon": lon, "mag": mag, "time": time});
        let t = "2026-12-25T00:00:00Z";
        let list = json!([
            q(1, 36.0, 25.0, 4.5, t),
            q(2, 39.5, 20.0, 3.2, t),
            q(3, 36.0, 25.0, 3.2, t),
            q(4, 39.5, 20.0, 5.0, "2026-12-24T12:00:00Z")
        ]);
        let found = alerts("quakes", &list, &set, now);
        assert_eq!(found.iter().map(|a| a.key.as_str()).collect::<Vec<_>>(), ["q1", "q2"]);
        assert!(found[1].body.contains("from Home"));
        let fires = json!([{"lat": 39.65, "lon": 19.9, "time": t}, {"lat": 37.0, "lon": 22.0, "time": t}]);
        assert_eq!(alerts("fires", &fires, &set, now).len(), 1);
    }

    #[test]
    fn keeps_only_sensible_settings() {
        let s = settings(&json!({"places": [{"name": "  ", "lat": 1, "lon": 1}, {"name": "x".repeat(99), "lat": 1, "lon": 1}, {"name": "far", "lat": 99, "lon": 1}], "extra": 1}));
        assert_eq!(s["places"].as_array().unwrap().len(), 1);
        assert_eq!(s["places"][0]["name"].as_str().unwrap().len(), 40);
        assert!(s.get("extra").is_none());
    }

    #[test]
    fn matches_readings_to_points() {
        let points = vec![("A".to_string(), 1.0, 2.0), (String::new(), 3.0, 4.0)];
        let body = r#"[{"current":{"wave_height":1.2}},{"current":{"wave_height":null}}]"#;
        let r = readings(body, &points, "wave_height").unwrap();
        assert_eq!(r.as_array().unwrap().len(), 1);
        assert_eq!(r[0]["name"], "A");
        assert_eq!(readings(r#"{"current":{"european_aqi":20}}"#, &points, "european_aqi").unwrap()[0]["lat"], 1.0);
        assert!(readings(r#"{"error":true}"#, &points, "x").is_err());
    }
}
