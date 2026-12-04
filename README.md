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

Assuming you also have an ECOWITT GW1101 with WS69:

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

    ecowitt_listener:
        container_name: ecowitt_listener
        image: bentasker12/ecowitt_listener:latest
        ports:
            # Configure your WS69 to post data to this port. The listener has
            # no authentication, so anyone who can reach it can write readings.
            # Bind it to your LAN address only, never 0.0.0.0 / the internet.
            - ${LAN_IP}:3001:8090
        depends_on:
            - influxdb
        environment:
            - INFLUX_URL=http://influxdb:8086
            - INFLUX_BUCKET=${INFLUXDB_BUCKET}
            # Write token for the weather bucket
            - INFLUX_TOKEN=${INFLUXDB_WRITE_TOKEN}
            - INFLUX_ORG=${INFLUXDB_ORG}
            - SPEED_KPH=yes
            - TEMP_C=yes
            - RAIN_MM=yes
            - PRESSURE_HPA=yes
            - MET_OFFICE_WOW_ENABLED=no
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
        restart: unless-stopped
```

### Security notes

- **Use separate, least-privilege InfluxDB tokens.** Give the listener a token
  that can only write to the weather bucket, and KOM a token that can only read
  it. That way a leaked KOM token can't alter or delete data:

  ```sh
  influx auth create --org "$INFLUXDB_ORG" --write-bucket "$BUCKET_ID" --description ecowitt_listener
  influx auth create --org "$INFLUXDB_ORG" --read-bucket "$BUCKET_ID" --description kom
  ```

- **Don't expose the listener or InfluxDB to the internet.** Only KOM's port
  needs to be public. Ideally put it behind a reverse proxy that terminates TLS.
- KOM runs as an unprivileged user (`65534`) and listens on port 5000 inside the
  container.

## Manually starting

```sh
## Backend
cd backend/
cargo fetch
cargo build
export $(cat .env | xargs)
./target/debug/kom

# Frontend
cd frontend/
corepack yarn
corepack yarn dev
```
