//! Ships, from the Open Waters AIS stream. It needs no key for a box up to
//! about 10 by 10 degrees.

use serde_json::{json, Value};
use std::collections::HashMap;

pub const URL: &str = "wss://ais.openwaters.io/v1/stream";

/// The message that asks for an area. Sending another replaces it.
pub fn subscribe(area: crate::area::Area) -> String {
    let a = area.for_ships();
    json!({"type": "subscribe", "bbox": [[a.south, a.west, a.north, a.east]], "snapshot": true}).to_string()
}

/// A ship not heard from for this long is dropped.
const KEEP: u64 = 20 * 60;
const MOST: usize = 4000;

#[derive(Default)]
pub struct Fleet {
    ships: HashMap<u64, Ship>,
    names: HashMap<u64, String>,
}

struct Ship {
    lat: f64,
    lon: f64,
    speed: Option<f64>,
    course: Option<f64>,
    source: String,
    at: u64,
}

/// What one frame from the stream was.
#[derive(Debug, PartialEq)]
pub enum Took {
    Position,
    Other,
    Refused(String),
}

fn name_in(message: &Value) -> Option<String> {
    [&message["Name"], &message["ReportA"]["Name"]]
        .into_iter()
        .filter_map(Value::as_str)
        // AIS pads names with @ and spaces.
        .map(|n| n.trim_matches(|c: char| c == '@' || c.is_whitespace()).to_string())
        .find(|n| !n.is_empty())
}

impl Fleet {
    pub fn take(&mut self, frame: &str, now: u64) -> Took {
        let Ok(v) = serde_json::from_str::<Value>(frame) else { return Took::Other };
        if v["type"] == "error" {
            return Took::Refused(v["error"].as_str().unwrap_or("refused").to_string());
        }
        if v["type"] != "event" {
            return Took::Other;
        }
        let Some(mmsi) = v["mmsi"].as_u64().or_else(|| v["mmsi"].as_str()?.parse().ok()) else { return Took::Other };
        let message = &v["message"];
        if let Some(name) = name_in(message) {
            if self.names.len() < MOST * 2 || self.names.contains_key(&mmsi) {
                self.names.insert(mmsi, name);
            }
        }
        // Only ships: shore stations and buoys also report positions.
        if !v["msg_type"].as_str().is_some_and(|t| t.ends_with("PositionReport")) {
            return Took::Other;
        }
        let (Some(lat), Some(lon)) = (v["lat"].as_f64(), v["lon"].as_f64()) else { return Took::Other };
        if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
            return Took::Other;
        }
        if self.ships.len() >= MOST && !self.ships.contains_key(&mmsi) {
            return Took::Other;
        }
        self.ships.insert(
            mmsi,
            Ship {
                lat,
                lon,
                // 102.3 and 360 are AIS for "not known".
                speed: message["Sog"].as_f64().filter(|s| *s < 102.0),
                course: message["Cog"].as_f64().filter(|c| *c < 360.0),
                source: v["source"].as_str().unwrap_or("").to_string(),
                at: now,
            },
        );
        Took::Position
    }

    pub fn list(&mut self, now: u64) -> Value {
        self.ships.retain(|_, s| now.saturating_sub(s.at) < KEEP);
        let names = &self.names;
        Value::Array(
            self.ships
                .iter()
                .map(|(mmsi, s)| {
                    json!({"id": mmsi, "name": names.get(mmsi), "lat": s.lat, "lon": s.lon,
                           "speed": s.speed, "course": s.course, "source": s.source, "seen": s.at})
                })
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_positions_names_them_and_forgets_old_ones() {
        let mut fleet = Fleet::default();
        let pos = r#"{"type":"event","mmsi":239000001,"msg_type":"PositionReport","lat":37.9,"lon":23.6,"source":"x","message":{"Sog":12.5,"Cog":360}}"#;
        let name = r#"{"type":"event","mmsi":239000001,"msg_type":"ShipStaticData","message":{"Name":"BLUE STAR@@@  "}}"#;
        assert_eq!(fleet.take(pos, 100), Took::Position);
        assert_eq!(fleet.take(name, 101), Took::Other);
        let list = fleet.list(101);
        assert_eq!(list[0]["name"], "BLUE STAR");
        assert_eq!(list[0]["speed"], 12.5);
        assert!(list[0]["course"].is_null());
        assert!(fleet.list(100 + KEEP).as_array().unwrap().is_empty());
    }

    #[test]
    fn reports_a_refusal_and_ignores_noise() {
        let mut fleet = Fleet::default();
        assert_eq!(fleet.take(r#"{"type":"error","error":"bbox not allowed"}"#, 0), Took::Refused("bbox not allowed".into()));
        assert_eq!(fleet.take(r#"{"type":"welcome"}"#, 0), Took::Other);
        assert_eq!(fleet.take("garbage", 0), Took::Other);
    }
}
