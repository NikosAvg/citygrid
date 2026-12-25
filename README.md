# City Grid

A live control room for Greece: earthquakes, flights, ships, fires, weather and wind, and grid load on one screen.

## Run

    cargo run --release              # in the browser, http://127.0.0.1:7979
    cargo run --release -- --demo    # made-up data, no connection needed

## Desktop app

    cargo install tauri-cli --version "^2" --locked
    cd desktop && cargo tauri build

The app appears in `target/release/bundle/`.

## Controls

Drag to move, Shift-drag to tilt, scroll to zoom. Click an earthquake in the list to fly to it.

The feeds follow the map: move elsewhere and earthquakes, flights, ships, fires and weather are asked for that area. A very wide view only fetches its middle (at most about 30 by 40 degrees, ships 10 by 10). Power and earthquake alerts stay about Greece.

## Data

| Layer | Source | Asked every | Terms |
|---|---|---|---|
| Earthquakes | EMSC (seismicportal.eu) | 1 min | CC BY 4.0 |
| Flights | OpenSky Network, no account | 8 to 16 min, only while open | 400 credits a day; a bigger area costs more |
| Weather | Open-Meteo.com | 15 min | free for non-commercial use, CC BY 4.0 |
| Grid load | ADMIE daily files | 1 h | yesterday's load, not live |
| Ships | Open Waters AIS | live stream, only while open | licence depends on each source; commercial use needs a paid plan |
| Fires | NASA FIRMS | 15 min | free key, entered with the KEYS button |

A banner and beep announce a fresh earthquake at or above the level you pick. Sound starts after your first click.

The fire key is stored in `keys.json` in the data folder, which git ignores.

Ship coverage depends on volunteer and official receivers and may be thin. Not for navigation.

Aircraft positions between readings are estimated from speed and heading.

Map outline: Natural Earth, via world-atlas. Code: MIT.
