//! ADMIE publishes the grid's load as one spreadsheet a day. Its layout is not
//! documented, so this looks for a line of 24 hourly figures and says which
//! line it took.

use calamine::{Data, Reader};
use serde_json::{json, Value};
use std::io::Cursor;

pub fn list_url(from: &str, to: &str) -> String {
    format!("https://www.admie.gr/getOperationMarketFilewRange?dateStart={from}&dateEnd={to}&FileCategory=RealTimeSCADASystemLoad")
}

/// The newest file in the listing: its address and the day it covers.
pub fn newest(body: &str) -> Result<(String, String), String> {
    let root: Value = serde_json::from_str(body).map_err(|e| format!("unreadable answer: {e}"))?;
    root.as_array()
        .ok_or("no file list in the answer")?
        .iter()
        .filter_map(|f| {
            let path = f["file_path"].as_str()?;
            // Only ever download from ADMIE itself.
            if !path.starts_with("https://www.admie.gr/") {
                return None;
            }
            // Names begin with the covered day, so they sort by date.
            let name = path.rsplit('/').next()?;
            Some((name.to_string(), path.to_string(), f["file_fromdate"].as_str().unwrap_or("").to_string()))
        })
        .max()
        .map(|(_, path, day)| (path, day))
        .ok_or_else(|| "ADMIE has no load file for the last few days".into())
}

#[derive(Debug, Clone)]
pub enum Cell {
    Number(f64),
    Text(String),
    Other,
}

struct Series {
    label: String,
    hours: Vec<f64>,
}

fn series_in(line: &[Cell]) -> Option<Series> {
    let mut label = String::new();
    let mut run: Vec<f64> = Vec::new();
    for cell in line.iter().chain([&Cell::Other]) {
        match cell {
            Cell::Number(n) => run.push(*n),
            other => {
                // A line that just counts 1, 2, 3… is the header, not data.
                let counting = run.windows(2).all(|w| (w[1] - w[0] - 1.0).abs() < 1e-9);
                if run.len() >= 24 && !counting {
                    run.truncate(24);
                    return Some(Series { label, hours: run });
                }
                run.clear();
                if let Cell::Text(t) = other {
                    if !t.trim().is_empty() {
                        label = t.trim().to_string();
                    }
                }
            }
        }
    }
    None
}

/// Picks the total load among all 24-figure lines, across or down the sheet.
pub fn hourly(grid: &[Vec<Cell>]) -> Option<(String, Vec<f64>)> {
    let width = grid.iter().map(Vec::len).max().unwrap_or(0);
    let columns = (0..width).map(|c| grid.iter().map(|r| r.get(c).cloned().unwrap_or(Cell::Other)).collect::<Vec<_>>());
    let found: Vec<Series> = grid
        .iter()
        .filter_map(|r| series_in(r))
        .chain(columns.filter_map(|c| series_in(&c)))
        // Greek system load is a few thousand MW. This skips hour and date columns.
        .filter(|s| s.hours.iter().all(|h| (500.0..20_000.0).contains(h)))
        .collect();
    let named = |s: &Series| {
        let l = s.label.to_lowercase();
        ["net load", "total", "system load", "καθαρ", "συνολ", "σύνολ", "φορτίο"].iter().any(|k| l.contains(k))
    };
    let size = |s: &Series| s.hours.iter().sum::<f64>();
    found
        .iter()
        .max_by(|a, b| (named(a), size(a)).partial_cmp(&(named(b), size(b))).unwrap_or(std::cmp::Ordering::Equal))
        .map(|s| (s.label.clone(), s.hours.clone()))
}

pub fn read(bytes: Vec<u8>, day: &str) -> Result<Value, String> {
    let mut book = calamine::open_workbook_auto_from_rs(Cursor::new(bytes)).map_err(|e| format!("could not open ADMIE's spreadsheet: {e}"))?;
    for name in book.sheet_names().to_vec() {
        let Ok(range) = book.worksheet_range(&name) else { continue };
        let grid: Vec<Vec<Cell>> = range
            .rows()
            .map(|r| {
                r.iter()
                    .map(|c| match c {
                        Data::Float(f) => Cell::Number(*f),
                        Data::Int(i) => Cell::Number(*i as f64),
                        Data::String(s) => Cell::Text(s.clone()),
                        _ => Cell::Other,
                    })
                    .collect()
            })
            .collect();
        if let Some((label, hours)) = hourly(&grid) {
            return Ok(json!({ "day": day, "label": label, "hours": hours }));
        }
    }
    Err("found no hourly load figures in ADMIE's spreadsheet".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use Cell::{Number as N, Other as O};

    fn text(s: &str) -> Cell {
        Cell::Text(s.into())
    }

    fn line(label: &str, base: f64, extra_total: bool) -> Vec<Cell> {
        let mut r = vec![text(label)];
        r.extend((0..24).map(|h| N(base + h as f64 * 3.0)));
        if extra_total {
            r.push(N(base * 24.0));
        }
        r
    }

    #[test]
    fn takes_the_total_line_not_the_header_or_a_part() {
        let header: Vec<Cell> = std::iter::once(O).chain((1..=24).map(|h| N(h as f64))).collect();
        let grid = vec![vec![text("System Load")], header, line("Lignite area", 900.0, false), line("Net Load", 5000.0, true)];
        let (label, hours) = hourly(&grid).unwrap();
        assert_eq!(label, "Net Load");
        assert_eq!(hours.len(), 24);
        assert_eq!(hours[0], 5000.0);
    }

    #[test]
    fn reads_a_sheet_laid_out_downwards() {
        let mut grid = vec![vec![text("Hour"), text("Total load")]];
        grid.extend((1..=24).map(|h| vec![N(h as f64), N(4000.0 + h as f64 * 7.0)]));
        let (label, hours) = hourly(&grid).unwrap();
        assert_eq!(label, "Total load");
        assert_eq!(hours[23], 4168.0);
    }

    #[test]
    fn says_nothing_when_there_is_nothing() {
        assert!(hourly(&[vec![text("no data"), N(1.0)]]).is_none());
    }

    #[test]
    fn picks_the_latest_day_and_only_from_admie() {
        let body = r#"[{"file_path":"https://www.admie.gr/a/20261222_x.xls","file_fromdate":"22.12.2026"},
                       {"file_path":"https://www.admie.gr/a/20261224_x.xls","file_fromdate":"24.12.2026"},
                       {"file_path":"https://elsewhere.example/20261230_x.xls"}]"#;
        assert_eq!(newest(body).unwrap().1, "24.12.2026");
    }
}
