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
    Readings are converted to metric and written to the `weather` measurement.
  - `echonet`: polls an ECHONET Lite air conditioner (e.g. a Mitsubishi Wi-Fi
    adapter with ECHONET Lite turned on) for its room temperature. Each one
    appears in the UI as an extra indoor room.

Every source is tagged with a `location`, so one bucket can hold several sites.
`kom` shows one location, set with `LOCATION`.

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
        environment:
            - INFLUX_URL=http://influxdb:8086
            - INFLUX_BUCKET=${INFLUXDB_BUCKET}
            # Read-only token for the weather bucket; KOM never writes
            - INFLUX_TOKEN=${INFLUXDB_READ_TOKEN}
            - INFLUX_ORG=${INFLUXDB_ORG}
            - TZ=${TZ}
            - LAT=${LAT}
            - LONG=${LONG}
            # The `location` from kom-ingest.toml to show
            - LOCATION=${LOCATION}
            # Also show readings stored before kom-ingest (they have no location)
            - LOCATION_INCLUDE_UNTAGGED=true
            - SITE_NAME=${SITE_NAME}
            # Optional: name for the console's own indoor sensor (default "Inside")
            - INDOOR_NAME=${INDOOR_NAME}
            # Optional: a BOM radar loop, e.g. IDR713 and "Sydney (Terrey Hills) 128 km".
            # Leave RADAR_ID unset to hide the Radar tab.
            - RADAR_ID=${RADAR_ID}
            - RADAR_NAME=${RADAR_NAME}
        restart: unless-stopped
```

`kom` settings (all also available as command-line flags; `kom --help`):

| Variable | Required | Meaning |
|---|---|---|
| `INFLUX_URL`, `INFLUX_ORG`, `INFLUX_BUCKET`, `INFLUX_TOKEN` | yes | Where the readings are |
| `LAT`, `LONG` | yes | Station position, for sunrise and sunset |
| `LOCATION` | no | Location to show. Unset shows every point in the bucket |
| `LOCATION_INCLUDE_UNTAGGED` | no | `true` to also show points with no location tag |
| `SITE_NAME` | no | Place name in the header and page title |
| `INDOOR_NAME` | no | Name of the console's indoor sensor when there are several rooms |
| `RADAR_ID`, `RADAR_NAME` | no | BOM radar product and its description |

Run `kom-ingest --dry-run` to print what it would write instead of writing it.

### Moving from ecowitt_listener

`kom-ingest` writes the same measurement, field names and tags (`model`,
`submitted_by`) as the `bentasker12/ecowitt_listener` container, plus a
`location` tag. To switch, stop the listener, start `kom-ingest` on the port
the gateway already uploads to, and set `LOCATION_INCLUDE_UNTAGGED=true` so
older readings stay visible.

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
