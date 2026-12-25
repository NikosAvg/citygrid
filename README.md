# City Grid

A live control room for Greece: earthquakes, flights, ships, fires, weather and wind, and grid load on one screen.

![City Grid](docs/images/main.png)

*Screenshots use made-up demo data.*

**[Download for Mac](../../releases/latest)** · **[User guide](docs/GUIDE.md)**

## Install on a Mac

1. Open the [latest release](../../releases/latest) and download the `.dmg`: `aarch64` for Apple Silicon (M1 and later), `x64` for Intel.
2. Open it and drag City Grid to Applications.
3. The app is not notarised by Apple, so the first launch is blocked. Press **Open Anyway** in *System Settings → Privacy & Security*, or run:

```sh
xattr -cr "/Applications/City Grid.app"
```

## Build it yourself

    cargo run --release              # in the browser, http://127.0.0.1:7979
    cargo run --release -- --demo    # made-up data, no connection needed

## Desktop app

    cargo install tauri-cli --version "^2" --locked
    cd desktop && cargo tauri build

The app appears in `target/release/bundle/`.

## Releasing

Pushing a tag such as `v0.5.0` builds the Mac app on GitHub and attaches it to a draft release. The app is not notarised, so the first launch needs "Open Anyway" in System Settings.

## Controls

Drag to move, Shift-drag to tilt, scroll to zoom. Click an earthquake in the list to fly to it.

Click a plane, ship, quake or heat spot for details; planes and ships also show the trail recorded for them. Type in the search box and press Enter to fly to a place.

**SEA** shows wave height and direction, **AIR** the European air quality index. Both are off until you turn them on. **NIGHT** shades where the sun is down.

Click an empty spot for the weather, air and waves there, and to watch it. **PLACES** lists watched places (quakes of M3 or more within 100 km and heat spots within 30 km raise an alert) and saved views, and turns notifications on. They arrive only while the app is running.

**SUMMARY** sums up what is on the feeds now. **TOUR** hides the panels and drifts between recent events; press any key or click to leave.

The slider replays the last 24 hours. Quakes and heat spots come with their own times. Planes and ships are recorded every 2 minutes while the app is open, into `history.jsonl` in the data folder. Weather is not replayed.

The feeds follow the map: move elsewhere and earthquakes, flights, ships, fires and weather are asked for that area. A very wide view only fetches its middle (at most about 30 by 40 degrees, ships 10 by 10). Power and earthquake alerts stay about Greece.

## Data

| Layer | Source | Asked every | Terms |
|---|---|---|---|
| Earthquakes | EMSC (seismicportal.eu) | 1 min | CC BY 4.0 |
| Flights | OpenSky Network, no account | 8 to 16 min, only while open | 400 credits a day; a bigger area costs more |
| Weather | Open-Meteo.com | 15 min | free for non-commercial use, CC BY 4.0 |
| Grid load | ADMIE daily files | 1 h | yesterday's load, not live |
| Ships | Open Waters AIS | live stream, only while open | licence depends on each source; commercial use needs a paid plan |
| Waves | Open-Meteo marine | 30 min, only while shown | free for non-commercial use |
| Air quality | CAMS ENSEMBLE via Open-Meteo | 1 h, only while shown | free with attribution |
| Fires | NASA FIRMS | 15 min | free key, entered with the KEYS button |

A banner and beep announce a fresh earthquake at or above the level you pick. Sound starts after your first click.

The fire key is stored in `keys.json` in the data folder, which git ignores.

Ship coverage depends on volunteer and official receivers and may be thin. Not for navigation.

Aircraft positions between readings are estimated from speed and heading.

Map outline: Natural Earth, via world-atlas. Place names: GeoNames (CC BY 4.0), via all-the-cities. Code: MIT.
