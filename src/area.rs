//! The part of the world the feeds are asked about. It follows the map.

/// Largest spans asked for, so a zoomed-out map cannot ask for everything.
const MAX_LAT: f64 = 30.0;
const MAX_LON: f64 = 40.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub south: f64,
    pub west: f64,
    pub north: f64,
    pub east: f64,
}

pub const GREECE: Area = Area { south: 34.5, west: 19.0, north: 42.0, east: 30.0 };

/// Keeps the middle of `low..high` if it is wider than `most`.
fn limit(low: f64, high: f64, most: f64) -> (f64, f64) {
    let (middle, half) = ((low + high) / 2.0, (high - low).min(most) / 2.0);
    (middle - half, middle + half)
}

impl Area {
    /// Reads "south,west,north,east".
    pub fn parse(text: &str) -> Option<Area> {
        let v: Vec<f64> = text.split(',').map(|n| n.parse().ok()).collect::<Option<_>>()?;
        let [s, w, n, e] = v[..] else { return None };
        let (s, n) = (s.max(-85.0), n.min(85.0));
        let (w, e) = (w.max(-180.0), e.min(180.0));
        (s < n && w < e).then_some(Area { south: s, west: w, north: n, east: e })
    }

    pub fn size(&self) -> f64 {
        (self.north - self.south) * (self.east - self.west)
    }

    pub fn contains(&self, other: &Area) -> bool {
        self.south <= other.south && self.west <= other.west && self.north >= other.north && self.east >= other.east
    }

    /// The area to ask for now that the map shows `view`, or nothing if the
    /// current one still serves. Small moves must not cause new requests.
    pub fn follow(&self, view: Area) -> Option<Area> {
        let (south, north) = limit(view.south, view.north, MAX_LAT);
        let (west, east) = limit(view.west, view.east, MAX_LON);
        let seen = Area { south, west, north, east };
        // A margin, then whole degrees.
        let (pad_lat, pad_lon) = ((north - south) * 0.1, (east - west) * 0.1);
        let wanted = Area {
            south: (south - pad_lat).floor().max(-85.0),
            west: (west - pad_lon).floor().max(-180.0),
            north: (north + pad_lat).ceil().min(85.0),
            east: (east + pad_lon).ceil().min(180.0),
        };
        let serves = self.contains(&seen) && self.size() < wanted.size() * 3.0;
        (!serves && wanted != *self).then_some(wanted)
    }

    /// Cut to what the ship stream allows without a key.
    pub fn for_ships(&self) -> Area {
        let (south, north) = limit(self.south, self.north, 9.9);
        let (west, east) = limit(self.west, self.east, 9.9);
        Area { south, west, north, east }
    }

    /// What OpenSky charges for one look at this area.
    pub fn flight_credits(&self) -> u64 {
        match self.size() {
            s if s <= 25.0 => 1,
            s if s <= 100.0 => 2,
            s if s <= 400.0 => 3,
            _ => 4,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_moves_keep_the_area_and_big_ones_change_it() {
        let inside = Area { south: 36.0, west: 21.0, north: 40.0, east: 27.0 };
        assert_eq!(GREECE.follow(inside), None);
        let italy = Area { south: 40.0, west: 8.0, north: 46.0, east: 16.0 };
        let next = GREECE.follow(italy).unwrap();
        assert!(next.contains(&italy));
        assert_eq!(next.follow(italy), None);
        // Zooming far in narrows what is asked for.
        assert!(next.follow(Area { south: 42.0, west: 11.0, north: 43.0, east: 12.0 }).is_some());
    }

    #[test]
    fn a_world_view_is_limited() {
        let world = Area::parse("-90,-200,90,200").unwrap();
        let next = GREECE.follow(world).unwrap();
        assert!(next.north - next.south <= MAX_LAT * 1.2 + 2.0);
        assert_eq!(next.follow(world), None);
        assert!(next.for_ships().north - next.for_ships().south <= 9.91);
        assert_eq!(GREECE.flight_credits(), 2);
    }

    #[test]
    fn rejects_nonsense() {
        assert!(Area::parse("1,2,3").is_none());
        assert!(Area::parse("5,5,1,1").is_none());
        assert!(Area::parse("a,b,c,d").is_none());
        assert!(Area::parse("NaN,1,2,3").is_none() || Area::parse("NaN,1,2,3").unwrap().south == -85.0);
    }
}
