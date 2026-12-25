//! Turns each feed's answer into the small JSON the page draws. Nothing here
//! touches the network, so all of it can be tested.

use serde_json::{json, Value};

use crate::area::Area;

/// Places the weather is read for: name, latitude, longitude.
pub const CITIES: [(&str, f64, f64); 12] = [
    ("Athens", 37.98, 23.73),
    ("Thessaloniki", 40.64, 22.94),
    ("Corfu", 39.62, 19.92),
    ("Ioannina", 39.67, 20.85),
    ("Patras", 38.25, 21.73),
    ("Kalamata", 37.04, 22.11),
    ("Volos", 39.36, 22.94),
    ("Alexandroupoli", 40.85, 25.87),
    ("Mytilene", 39.10, 26.55),
    ("Naxos", 37.10, 25.38),
    ("Heraklion", 35.34, 25.13),
    ("Rhodes", 36.43, 28.22),
];

pub fn quake_url(area: Area) -> String {
    let Area { south: s, west: w, north: n, east: e } = area;
    format!("https://www.seismicportal.eu/fdsnws/event/1/query?format=json&orderby=time&limit=200&minlat={s}&maxlat={n}&minlon={w}&maxlon={e}")
}

pub fn flight_url(area: Area) -> String {
    let Area { south: s, west: w, north: n, east: e } = area;
    format!("https://opensky-network.org/api/states/all?lamin={s}&lomin={w}&lamax={n}&lomax={e}")
}

/// Where to read the weather: the Greek cities in view, or, away from them,
/// an even spread of unnamed points over the area.
pub fn places(area: Area) -> Vec<(String, f64, f64)> {
    let inside: Vec<_> = CITIES
        .iter()
        .filter(|(_, lat, lon)| (area.south..=area.north).contains(lat) && (area.west..=area.east).contains(lon))
        .map(|(name, lat, lon)| (name.to_string(), *lat, *lon))
        .collect();
    if inside.len() >= 3 {
        return inside;
    }
    let step = |low: f64, high: f64, i: u32, of: u32| ((low + (high - low) * (f64::from(i) + 0.5) / f64::from(of)) * 100.0).round() / 100.0;
    (0..3)
        .flat_map(|row| (0..4).map(move |col| (row, col)))
        .map(|(row, col)| (String::new(), step(area.south, area.north, row, 3), step(area.west, area.east, col, 4)))
        .collect()
}

pub fn weather_url(places: &[(String, f64, f64)]) -> String {
    let join = |f: fn(&(String, f64, f64)) -> f64| places.iter().map(|c| f(c).to_string()).collect::<Vec<_>>().join(",");
    format!(
        "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&current=temperature_2m,wind_speed_10m,wind_direction_10m,weather_code",
        join(|c| c.1),
        join(|c| c.2)
    )
}

/// NASA FIRMS: satellite heat detections of the last day. The key is part of
/// the address, so this address must never be shown or logged.
pub fn fire_url(key: &str, area: Area) -> String {
    let Area { south: s, west: w, north: n, east: e } = area;
    format!("https://firms.modaps.eosdis.nasa.gov/api/area/csv/{key}/VIIRS_NOAA20_NRT/{w},{s},{e},{n}/2")
}

/// The answer is CSV; columns are found by their names.
pub fn fires(body: &str) -> Result<Value, String> {
    let mut lines = body.lines();
    let head: Vec<&str> = lines.next().unwrap_or("").split(',').map(str::trim).collect();
    let column = |name: &str| head.iter().position(|h| *h == name);
    let (Some(lat), Some(lon)) = (column("latitude"), column("longitude")) else {
        return Err("NASA did not send fire data; check the key".into());
    };
    let (date, time, confidence, frp) = (column("acq_date"), column("acq_time"), column("confidence"), column("frp"));
    let out = lines
        .filter_map(|line| {
            let cells: Vec<&str> = line.split(',').collect();
            let text = |i: Option<usize>| i.and_then(|i| cells.get(i)).map(|c| c.trim()).unwrap_or("");
            // Times are UTC as HHMM, without leading zeros.
            let hhmm = format!("{:0>4}", text(time));
            let when = (hhmm.len() == 4 && hhmm.is_ascii()).then(|| format!("{}T{}:{}:00Z", text(date), &hhmm[..2], &hhmm[2..]));
            Some(json!({
                "lat": text(Some(lat)).parse::<f64>().ok()?,
                "lon": text(Some(lon)).parse::<f64>().ok()?,
                "time": when,
                "confidence": text(confidence),
                "power": text(frp).parse::<f64>().ok(),
            }))
        })
        .collect();
    Ok(Value::Array(out))
}

/// EMSC GeoJSON. Property names are matched without regard to case.
pub fn quakes(body: &str) -> Result<Value, String> {
    let root: Value = serde_json::from_str(body).map_err(|e| format!("unreadable answer: {e}"))?;
    let features = root["features"].as_array().ok_or("no earthquake list in the answer")?;
    let mut out = Vec::new();
    for feature in features {
        let Some(props) = feature["properties"].as_object() else { continue };
        let get = |name: &str| props.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.clone());
        let coords = &feature["geometry"]["coordinates"];
        let lat = get("lat").and_then(|v| v.as_f64()).or_else(|| coords[1].as_f64());
        let lon = get("lon").and_then(|v| v.as_f64()).or_else(|| coords[0].as_f64());
        let (Some(lat), Some(lon), Some(mag)) = (lat, lon, get("mag").and_then(|v| v.as_f64())) else { continue };
        let Some(time) = get("time").and_then(|v| v.as_str().map(str::to_owned)) else { continue };
        out.push(json!({
            "id": get("unid").or_else(|| get("source_id")).unwrap_or_else(|| json!(format!("{time}/{lat}/{lon}"))),
            "time": time,
            "lat": lat,
            "lon": lon,
            "mag": mag,
            "depth": get("depth").and_then(|v| v.as_f64()),
            "place": get("flynn_region").and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default(),
        }));
    }
    Ok(Value::Array(out))
}

/// Adds the quakes of `more` that `list` lacks, newest first.
pub fn merge(list: &mut Value, more: Value) {
    let (Value::Array(list), Value::Array(more)) = (list, more) else { return };
    for quake in more {
        if !list.iter().any(|q| q["id"] == quake["id"]) {
            list.push(quake);
        }
    }
    list.sort_by(|a, b| b["time"].as_str().cmp(&a["time"].as_str()));
}

/// OpenSky state vectors, which are arrays addressed by position.
pub fn flights(body: &str) -> Result<Value, String> {
    let root: Value = serde_json::from_str(body).map_err(|e| format!("unreadable answer: {e}"))?;
    if !root["time"].is_number() {
        return Err("no flight list in the answer".into());
    }
    let mut out = Vec::new();
    // An empty sky comes back as `"states": null`.
    for s in root["states"].as_array().map(Vec::as_slice).unwrap_or_default() {
        let (Some(lon), Some(lat)) = (s[5].as_f64(), s[6].as_f64()) else { continue };
        if s[8].as_bool() == Some(true) {
            continue;
        }
        out.push(json!({
            "id": s[0],
            "call": s[1].as_str().unwrap_or("").trim(),
            "country": s[2],
            "lon": lon,
            "lat": lat,
            "alt": s[7].as_f64().or_else(|| s[13].as_f64()),
            "speed": s[9].as_f64(),
            "track": s[10].as_f64(),
            "seen": s[3].as_i64().or_else(|| s[4].as_i64()),
        }));
    }
    Ok(Value::Array(out))
}

/// Open-Meteo answers with a list, one entry per place, in the order asked.
pub fn weather(body: &str, places: &[(String, f64, f64)]) -> Result<Value, String> {
    let root: Value = serde_json::from_str(body).map_err(|e| format!("unreadable answer: {e}"))?;
    let list = root.as_array().ok_or("no weather list in the answer")?;
    let out: Vec<Value> = places
        .iter()
        .zip(list)
        .filter(|(_, w)| w["current"]["temperature_2m"].is_number())
        .map(|((name, lat, lon), w)| {
            let c = &w["current"];
            json!({
                "name": name, "lat": lat, "lon": lon,
                "temp": c["temperature_2m"],
                "wind": c["wind_speed_10m"],
                "dir": c["wind_direction_10m"],
                "code": c["weather_code"],
            })
        })
        .collect();
    Ok(Value::Array(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_earthquakes_whatever_the_case_of_the_names() {
        let body = r#"{"type":"FeatureCollection","features":[
            {"geometry":{"coordinates":[20.7,38.2,-8]},"properties":{"unid":"a","time":"2026-12-25T01:02:03.0Z","mag":3.1,"depth":8,"flynn_region":"GREECE"}},
            {"geometry":{"coordinates":[22,37,-5]},"properties":{"Time":"2026-12-25T00:00:00Z","Mag":2.0,"Lat":37.5,"Lon":22.5,"Flynn_region":"X"}},
            {"geometry":null,"properties":{"time":"2026-12-25T00:00:00Z"}}]}"#;
        let q = quakes(body).unwrap();
        assert_eq!(q.as_array().unwrap().len(), 2);
        assert_eq!(q[0]["lat"], 38.2);
        assert_eq!(q[1]["lat"], 37.5);
        assert_eq!(q[1]["place"], "X");
    }

    #[test]
    fn reads_flights_and_skips_parked_ones() {
        let body = r#"{"time":1,"states":[
            ["abc","AEE1    ","Greece",10,11,23.9,37.9,9000,false,230,45,0,null,9100,null,false,0],
            ["def","X","Greece",10,11,23.9,37.9,0,true,0,0,0,null,0,null,false,0],
            ["ghi","Y","Greece",null,11,null,null,0,false,0,0,0,null,0,null,false,0]]}"#;
        let f = flights(body).unwrap();
        assert_eq!(f.as_array().unwrap().len(), 1);
        assert_eq!(f[0]["call"], "AEE1");
        assert_eq!(f[0]["track"], 45.0);
        assert!(flights(r#"{"time":1,"states":null}"#).unwrap().as_array().unwrap().is_empty());
        assert!(flights("<html>").is_err());
    }

    #[test]
    fn reads_fires_by_column_name() {
        let csv = "latitude,longitude,bright_ti4,acq_date,acq_time,confidence,frp\n38.5,23.1,330,2026-12-25,47,n,4.2\nbad,row\n";
        let f = fires(csv).unwrap();
        assert_eq!(f.as_array().unwrap().len(), 1);
        assert_eq!(f[0]["time"], "2026-12-25T00:47:00Z");
        assert_eq!(f[0]["power"], 4.2);
        assert!(fires("Invalid MAP_KEY.").is_err());
    }

    #[test]
    fn spreads_weather_points_away_from_greece() {
        assert_eq!(places(crate::area::GREECE).len(), CITIES.len());
        let japan = places(Area { south: 30.0, west: 130.0, north: 40.0, east: 145.0 });
        assert_eq!(japan.len(), 12);
        assert!(japan.iter().all(|p| p.0.is_empty() && p.1 > 30.0 && p.2 < 145.0));
    }

    #[test]
    fn matches_weather_to_places_in_order() {
        let body = r#"[{"current":{"temperature_2m":14.5,"wind_speed_10m":20,"wind_direction_10m":90,"weather_code":3}},
                       {"current":{"temperature_2m":9}}]"#;
        let places = places(crate::area::GREECE);
        let w = weather(body, &places).unwrap();
        assert_eq!(w[0]["name"], "Athens");
        assert_eq!(w[1]["name"], "Thessaloniki");
        assert_eq!(w[1]["temp"], 9);
    }
}
