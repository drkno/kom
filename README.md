# KOM - The Knox of Meteorology

A parody of [BOM](https://beta.bom.gov.au) with real weather station data from a local weather station.

See [weather.makereti.co.nz](https://weather.makereti.co.nz).

## Why

Why not. Also having your own weather site is fun.

## Was this vibe-coded

The vibes are strong with this one.

## Contributing

Contributions welcome, but they must remain compatible with my own weather station if I still have one.

## Deploying

KOM is two programs in one image:

- **`kom`** serves the site from InfluxDB (read-only).
- **`kom-ingest`** collects readings into InfluxDB. Its sources are listed in a
  TOML file (see [`kom-ingest.example.toml`](kom-ingest.example.toml)). Today it
  understands:
  - `ecowitt`: uploads from an Ecowitt gateway (GW1000/GW1100/GW2000 with a
    WS69 or similar), using the gateway's "Customized" Ecowitt-protocol upload.
    Readings are converted to metric and written to the `weather` measurement,
    along with `rainmm`: the rain since the previous upload, worked out from
    the gauge's running total (which can go back to zero at any time).
  - `echonet`: polls an ECHONET Lite air conditioner (e.g. a Mitsubishi Wi-Fi
    adapter with ECHONET Lite turned on) for its room temperature. Each one
    appears in the UI as an extra indoor room.

Every source is tagged with a `location`, so one bucket can hold several sites.
`kom` shows them from a TOML file of locations (see
[`kom.example.toml`](kom.example.toml)), each with its own name, coordinates,
time zone and radar; with more than one, the header gets a location picker.

**docker-compose.yml**:

```yaml
services:
    influxdb:
        container_name: influxdb
        image: influxdb:latest
        volumes:
            - /share/Container/weather/influx:/var/lib/influxdb
        environment:
            - INFLUXDB_DB=db0
            - INFLUXDB_ADMIN_USER=${INFLUXDB_USERNAME}
            - INFLUXDB_ADMIN_PASSWORD=${INFLUXDB_PASSWORD}
        restart: unless-stopped

    kom-ingest:
        container_name: kom-ingest
        image: drkno/kom:latest
        entrypoint: /app/kom-ingest
        ports:
            # Ecowitt gateway uploads. Unauthenticated, so bind to your LAN
            # address only, never 0.0.0.0 / the internet.
            - ${LAN_IP}:8090:8090
            # ECHONET Lite: devices send their replies to port 3610 on this
            # host, so it must be published (only needed for echonet sources).
            - ${LAN_IP}:3610:3610/udp
        depends_on:
            - influxdb
        volumes:
            - ./kom-ingest.toml:/app/kom-ingest.toml:ro
            # Writable, for the sources' `state_file`s
            - ./kom-ingest-state:/app/state
        environment:
            - KOM_INGEST_CONFIG=/app/kom-ingest.toml
            - INFLUX_URL=http://influxdb:8086
            - INFLUX_BUCKET=${INFLUXDB_BUCKET}
            # Write token for the weather bucket
            - INFLUX_TOKEN=${INFLUXDB_WRITE_TOKEN}
            - INFLUX_ORG=${INFLUXDB_ORG}
        restart: unless-stopped

    kom:
        container_name: kom
        image: drkno/kom:latest
        ports:
            - 80:5000
        depends_on:
            - influxdb
        volumes:
            - ./kom.toml:/app/kom.toml:ro
        environment:
            - KOM_CONFIG=/app/kom.toml
            - INFLUX_URL=http://influxdb:8086
            - INFLUX_BUCKET=${INFLUXDB_BUCKET}
            # Read-only token for the weather bucket; KOM never writes
            - INFLUX_TOKEN=${INFLUXDB_READ_TOKEN}
            - INFLUX_ORG=${INFLUXDB_ORG}
            # Default time zone for locations that don't set one
            - TZ=${TZ}
        restart: unless-stopped
```

`kom` settings (all also available as command-line flags; `kom --help`):

| Variable | Required | Meaning |
|---|---|---|
| `INFLUX_URL`, `INFLUX_ORG`, `INFLUX_BUCKET`, `INFLUX_TOKEN` | yes | Where the readings are |
| `KOM_CONFIG` | yes* | Locations file (see [`kom.example.toml`](kom.example.toml)) |
| `TZ` | no | Time zone for locations that don't set their own |

\* Instead of `KOM_CONFIG`, a single location can still be described with
environment variables: `LAT`, `LONG` (required), `LOCATION` (unset shows every
point in the bucket), `LOCATION_INCLUDE_UNTAGGED`, `SITE_NAME`, `INDOOR_NAME`,
`RADAR_ID` and `RADAR_NAME`.

Run `kom-ingest --dry-run` to print what it would write instead of writing it.

### Moving from ecowitt_listener

`kom-ingest` writes the same measurement, field names and tags (`model`,
`submitted_by`) as the `bentasker12/ecowitt_listener` container, plus a
`location` tag. To switch, stop the listener, start `kom-ingest` on the port
the gateway already uploads to, and set `include_untagged = true` on the
location (or `LOCATION_INCLUDE_UNTAGGED=true`) so older readings stay visible.

The published listener image gets several units wrong, which `kom-ingest`
doesn't, so correct its old data before switching (multiply each field
in place, up to the switch-over time):

| Fields | Listener stored | Multiply by |
| --- | --- | --- |
| `windspeedkph`, `windgustkph`, `maxdailygustkph` | mph | 1.609344 |
| `baromrelhpa`, `baromabshpa` | hPa via 33.6585 per inHg | 33.8639 / 33.6585 |
| `vpd` | inHg | 3.38639 (to kPa) |
| `tf_ch1`..`tf_ch8`, `tf_co2` | °F | convert to °C |
| `*_piezo` rain (not `srain_piezo`) | inches | 25.4 |

### Rain from before `rainmm`

KOM adds up `rainmm` for rainfall. Readings written before `kom-ingest` wrote
it (by the listener, or older versions of `kom-ingest`) only have the running
total `totalrainmm`. Work out `rainmm` for them once, after the new
`kom-ingest` has written its first `rainmm`: back up the bucket, then run this
with a token that can write to it, setting `stop` to the time of that first
`rainmm` (the readings before it, including `kom-ingest`'s very first one,
are filled in):

```flux
from(bucket: "weather")
|> range(start: 0, stop: 2026-12-08T00:00:00Z)
|> filter(fn: (r) => r._measurement == "weather" and r._field == "totalrainmm")
|> group(columns: ["location"])
|> sort(columns: ["_time"])
|> duplicate(column: "_value", as: "total")
|> difference(keepFirst: true)
// A fall of more than 0.01 mm is the total being reset and counting up
// from zero again, so all of the new total is rain.
|> map(fn: (r) => ({r with _field: "rainmm", _value:
    if not exists r._value then 0.0
    else if r._value < -0.01 then r.total
    else if r._value > 0.0 then r._value
    else 0.0}))
|> drop(columns: ["total"])
|> to(bucket: "weather")
```

### Wind direction from before `winddir_east`

Wind direction wraps around (359° and 1° are both north), so KOM averages it
as a unit vector: `kom-ingest` writes `winddir_east` and `winddir_north` (the
sine and cosine of `winddir`) with each reading, which InfluxDB averages
for each hour. Readings from before it did have neither, so their hours have
no direction of their own (they show the last known one, or north) until
they're filled in. Do it the same way as the rain: after the new `kom-ingest`
has written its first `winddir_east`, back up the bucket and run this with a
token that can read and write it, setting `stop` to the time of that first
`winddir_east` (writing a reading's components again is harmless: they are
replaced with the same values):

```flux
import "math"

winddir = from(bucket: "weather")
|> range(start: 0, stop: 2026-12-08T00:00:00Z)
|> filter(fn: (r) => r._measurement == "weather" and r._field == "winddir")

winddir
|> map(fn: (r) => ({r with _field: "winddir_east", _value: math.sin(x: r._value * math.pi / 180.0)}))
|> to(bucket: "weather")

winddir
|> map(fn: (r) => ({r with _field: "winddir_north", _value: math.cos(x: r._value * math.pi / 180.0)}))
|> to(bucket: "weather")
```

### Security notes

- **Use separate, least-privilege InfluxDB tokens.** Give `kom-ingest` a token
  that can only write to the weather bucket, and KOM a token that can only read
  it. That way a leaked KOM token can't alter or delete data:

  ```sh
  influx auth create --org "$INFLUXDB_ORG" --write-bucket "$BUCKET_ID" --description kom-ingest
  influx auth create --org "$INFLUXDB_ORG" --read-bucket "$BUCKET_ID" --description kom
  ```

- **Don't expose `kom-ingest` or InfluxDB to the internet.** Ecowitt uploads
  are unauthenticated, so use the source's `allow` list (and optionally
  `passkey`) and keep the port on your LAN. Uploads are limited to one per
  sender every 5 seconds and 200 numeric fields with plain names.
- For `echonet` sources, set `strict_sender = true` when replies keep their
  real source address (published Docker ports normally do), so forged replies
  from elsewhere are ignored. Only KOM's port needs to be public.
  Ideally put it behind a reverse proxy that terminates TLS.
- Both programs run as an unprivileged user (`65534`). KOM listens on port 5000
  inside the container.

## Manually starting

```sh
## Backend
cd backend/
cargo fetch
cargo build
./target/debug/kom          # reads backend/.env

## Collector (prints instead of writing)
./target/debug/kom-ingest --config ../kom-ingest.toml --dry-run

# Frontend
cd frontend/
corepack yarn
corepack yarn dev
```
