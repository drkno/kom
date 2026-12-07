//! Polls ECHONET Lite home air conditioners (class 0x0130) over UDP.
//!
//! Each poll sends one Get request for the properties below and waits for
//! the reply. Devices send replies to port 3610 on the requesting host,
//! whatever port the request came from (and often from a source port other
//! than 3610), so one socket bound to 3610 is shared by every ECHONET source.
//! In a container, publish UDP 3610 so those replies are forwarded in.

use super::config::EchonetConfig;
use super::line::{FieldValue, Point, now_ns};
use super::writer::Writer;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicU16, Ordering};
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::sync::Mutex;

pub const PORT: u16 = 3610;
const CONTROLLER: [u8; 3] = [0x05, 0xFF, 0x01];
const ESV_GET: u8 = 0x62;
const ESV_GET_RES: u8 = 0x72;
/// "Get not possible" for at least one property; the rest are still valid.
const ESV_GET_SNA: u8 = 0x52;

const EPC_POWER: u8 = 0x80;
const EPC_ENERGY_WH: u8 = 0x85;
const EPC_POWER_W: u8 = 0x84;
const EPC_MODE: u8 = 0xB0;
const EPC_SETPOINT: u8 = 0xB3;
const EPC_HUMIDITY: u8 = 0xBA;
const EPC_ROOM_TEMP: u8 = 0xBB;
const EPC_OUTDOOR_TEMP: u8 = 0xBE;
const PROPERTIES: [u8; 8] = [
    EPC_POWER,
    EPC_MODE,
    EPC_SETPOINT,
    EPC_ROOM_TEMP,
    EPC_HUMIDITY,
    EPC_OUTDOOR_TEMP,
    EPC_POWER_W,
    EPC_ENERGY_WH,
];

const ATTEMPTS: usize = 3;
const REPLY_TIMEOUT: Duration = Duration::from_secs(3);

/// What one poll learned. Unsupported or unmeasurable properties are `None`.
#[derive(Debug, Default, PartialEq)]
pub struct Reading {
    pub on: Option<bool>,
    pub mode: Option<&'static str>,
    pub setpoint_c: Option<f64>,
    pub room_temp_c: Option<f64>,
    pub humidity: Option<f64>,
    pub outdoor_temp_c: Option<f64>,
    pub power_w: Option<f64>,
    pub energy_kwh: Option<f64>,
}

pub fn build_get(tid: u16, object: [u8; 3]) -> Vec<u8> {
    let mut frame = vec![0x10, 0x81];
    frame.extend_from_slice(&tid.to_be_bytes());
    frame.extend_from_slice(&CONTROLLER);
    frame.extend_from_slice(&object);
    frame.push(ESV_GET);
    frame.push(PROPERTIES.len() as u8);
    for epc in PROPERTIES {
        frame.extend_from_slice(&[epc, 0]);
    }
    frame
}

/// Parses a Get reply. `None` if it isn't a reply to `tid` from `object`.
pub fn parse_reply(frame: &[u8], tid: u16, object: [u8; 3]) -> Option<Reading> {
    if frame.len() < 12 || frame[0] != 0x10 || frame[1] != 0x81 {
        return None;
    }
    if u16::from_be_bytes([frame[2], frame[3]]) != tid || frame[4..7] != object {
        return None;
    }
    if frame[10] != ESV_GET_RES && frame[10] != ESV_GET_SNA {
        return None;
    }
    let count = frame[11] as usize;
    let mut reading = Reading::default();
    let mut at = 12;
    for _ in 0..count {
        let epc = *frame.get(at)?;
        let len = *frame.get(at + 1)? as usize;
        let data = frame.get(at + 2..at + 2 + len)?;
        at += 2 + len;
        decode(epc, data, &mut reading);
    }
    Some(reading)
}

fn decode(epc: u8, data: &[u8], reading: &mut Reading) {
    match (epc, data) {
        (EPC_POWER, [0x30]) => reading.on = Some(true),
        (EPC_POWER, [0x31]) => reading.on = Some(false),
        (EPC_MODE, [mode]) => {
            reading.mode = match mode {
                0x41 => Some("auto"),
                0x42 => Some("cool"),
                0x43 => Some("heat"),
                0x44 => Some("dry"),
                0x45 => Some("fan"),
                0x40 => Some("other"),
                _ => None,
            }
        }
        (EPC_SETPOINT, [t]) if *t <= 50 => reading.setpoint_c = Some(*t as f64),
        (EPC_HUMIDITY, [h]) if *h <= 100 => reading.humidity = Some(*h as f64),
        (EPC_ROOM_TEMP, [t]) => reading.room_temp_c = temperature(*t),
        (EPC_OUTDOOR_TEMP, [t]) => reading.outdoor_temp_c = temperature(*t),
        // 0xFFFE / 0xFFFF (and their 4-byte forms) mean underflow / overflow.
        (EPC_POWER_W, [a, b]) => {
            reading.power_w = match u16::from_be_bytes([*a, *b]) {
                0xFFFE..=0xFFFF => None,
                w => Some(w as f64),
            }
        }
        (EPC_ENERGY_WH, [a, b, c, d]) => {
            reading.energy_kwh = match u32::from_be_bytes([*a, *b, *c, *d]) {
                0xFFFF_FFFE..=0xFFFF_FFFF => None,
                wh => Some(wh as f64 / 1000.0),
            }
        }
        _ => {}
    }
}

/// Signed whole degrees. 0x7E means "can't measure", 0x7F overflow and
/// 0x80 underflow.
fn temperature(raw: u8) -> Option<f64> {
    match raw {
        0x7E..=0x80 => None,
        _ => Some(raw as i8 as f64),
    }
}

pub fn to_points(reading: &Reading, location: &str, room: &str, timestamp_ns: i128) -> Vec<Point> {
    let mut indoor = Point::new("indoor", timestamp_ns)
        .tag("location", location)
        .tag("room", room);
    if let Some(t) = reading.room_temp_c {
        indoor = indoor.float("tempc", t);
    }
    if let Some(h) = reading.humidity {
        indoor = indoor.float("humidity", h);
    }

    let mut hvac = Point::new("hvac", timestamp_ns)
        .tag("location", location)
        .tag("room", room);
    if let Some(on) = reading.on {
        hvac = hvac.field("on", FieldValue::Bool(on));
    }
    if let Some(mode) = reading.mode {
        hvac = hvac.field("mode", FieldValue::Text(mode.to_string()));
    }
    for (name, value) in [
        ("setpointc", reading.setpoint_c),
        ("outdoortempc", reading.outdoor_temp_c),
        ("powerw", reading.power_w),
        ("energykwh", reading.energy_kwh),
    ] {
        if let Some(v) = value {
            hvac = hvac.float(name, v);
        }
    }
    [indoor, hvac]
        .into_iter()
        .filter(Point::has_fields)
        .collect()
}

/// The socket every ECHONET source sends from.
pub struct Client {
    socket: Mutex<UdpSocket>,
    tid: AtomicU16,
}

impl Client {
    pub async fn bind(address: SocketAddr) -> std::io::Result<Arc<Self>> {
        let socket = UdpSocket::bind(address).await?;
        Ok(Arc::new(Self {
            socket: Mutex::new(socket),
            // A random start makes transaction ids harder to guess, so a
            // forged reply is less likely to be accepted.
            tid: AtomicU16::new(random_u16()),
        }))
    }

    /// With `strict_sender`, replies not sent from `host` are ignored.
    pub async fn poll(
        &self,
        host: IpAddr,
        object: [u8; 3],
        strict_sender: bool,
    ) -> std::io::Result<Reading> {
        // One request in flight at a time, so a reply can't reach the wrong poller.
        let socket = self.socket.lock().await;
        let mut buffer = [0u8; 1500];
        // Drop anything left over from an earlier, timed-out request.
        while socket.try_recv_from(&mut buffer).is_ok() {}

        for _ in 0..ATTEMPTS {
            let tid = self.tid.fetch_add(1, Ordering::Relaxed);
            socket
                .send_to(&build_get(tid, object), SocketAddr::new(host, PORT))
                .await?;
            let deadline = tokio::time::Instant::now() + REPLY_TIMEOUT;
            while let Ok(received) =
                tokio::time::timeout_at(deadline, socket.recv_from(&mut buffer)).await
            {
                // Replies are matched by transaction id and object, and by
                // sender only on request: NAT or a port proxy in front of a
                // container can change the address a reply appears to come from.
                let (len, from) = received?;
                if strict_sender && from.ip().to_canonical() != host.to_canonical() {
                    continue;
                }
                if let Some(reading) = parse_reply(&buffer[..len], tid, object) {
                    return Ok(reading);
                }
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            format!("no ECHONET Lite reply from {host}"),
        ))
    }
}

fn random_u16() -> u16 {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish() as u16
}

/// Polls one air conditioner every `config.interval`, forever.
pub async fn run(config: EchonetConfig, client: Arc<Client>, writer: Writer) {
    let object = config
        .object_bytes()
        .expect("object is checked when the config loads");
    let mut ticker = tokio::time::interval(config.interval);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut failing = false;
    tracing::info!(host = %config.host, room = %config.room, "polling ECHONET Lite");
    loop {
        ticker.tick().await;
        match client.poll(config.host, object, config.strict_sender).await {
            Ok(reading) => {
                if failing {
                    tracing::info!(host = %config.host, "ECHONET Lite device answering again");
                    failing = false;
                }
                tracing::debug!(host = %config.host, ?reading, "ECHONET Lite reading");
                writer.send(to_points(
                    &reading,
                    &config.location,
                    &config.room,
                    now_ns(),
                ));
            }
            Err(e) => {
                // Log the first failure of a run, not one per interval.
                if !failing {
                    tracing::warn!(host = %config.host, error = %e, "ECHONET Lite poll failed");
                    failing = true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overflow_codes_are_not_readings() {
        let mut reading = Reading::default();
        decode(EPC_POWER_W, &[0xFF, 0xFF], &mut reading);
        decode(EPC_ENERGY_WH, &[0xFF, 0xFF, 0xFF, 0xFE], &mut reading);
        assert_eq!(reading.power_w, None);
        assert_eq!(reading.energy_kwh, None);
        decode(EPC_POWER_W, &[0x01, 0x2C], &mut reading);
        decode(EPC_ENERGY_WH, &[0x00, 0x00, 0x30, 0x39], &mut reading);
        assert_eq!(reading.power_w, Some(300.0));
        assert_eq!(reading.energy_kwh, Some(12.345));
    }

    const AC: [u8; 3] = [0x01, 0x30, 0x01];

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn builds_get_request() {
        let frame = build_get(0x0102, AC);
        assert_eq!(
            &frame[..12],
            &hex("1081010205ff0101300162 08".replace(' ', "").as_str())[..]
        );
        assert_eq!(frame.len(), 12 + 2 * PROPERTIES.len());
    }

    #[test]
    fn parses_real_mitsubishi_reply() {
        // Captured from a Mitsubishi MAC-568IF-E adapter: on, cooling to
        // 20 °C, room 28 °C, no humidity or outdoor sensor, 161.4 kWh.
        let mut frame = hex("1081000701300105ff0152");
        frame.push(8);
        frame.extend(hex("800130b00142b30114bb011cba00be017e840085040002767 8"
            .replace(' ', "")
            .as_str()));
        let reading = parse_reply(&frame, 7, AC).unwrap();
        assert_eq!(
            reading,
            Reading {
                on: Some(true),
                mode: Some("cool"),
                setpoint_c: Some(20.0),
                room_temp_c: Some(28.0),
                humidity: None,
                outdoor_temp_c: None,
                power_w: None,
                energy_kwh: Some(161.4),
            }
        );
    }

    #[test]
    fn ignores_other_transactions_and_garbage() {
        let frame = hex("1081000701300105ff017201bb011c");
        assert!(parse_reply(&frame, 8, AC).is_none());
        assert!(parse_reply(&frame, 7, [0x01, 0x30, 0x02]).is_none());
        assert!(parse_reply(&frame[..10], 7, AC).is_none());
        // Truncated property data.
        assert!(parse_reply(&hex("1081000701300105ff017201bb02"), 7, AC).is_none());
        assert!(parse_reply(&frame, 7, AC).is_some());
    }

    #[test]
    fn negative_and_invalid_temperatures() {
        assert_eq!(temperature(0xFB), Some(-5.0));
        assert_eq!(temperature(0x7E), None);
        assert_eq!(temperature(0x80), None);
    }

    #[test]
    fn writes_indoor_and_hvac_points() {
        let reading = Reading {
            on: Some(false),
            mode: Some("heat"),
            room_temp_c: Some(21.0),
            ..Reading::default()
        };
        let lines: Vec<String> = to_points(&reading, "home", "Living room", 5)
            .iter()
            .map(Point::to_line)
            .collect();
        assert_eq!(
            lines,
            vec![
                r"indoor,location=home,room=Living\ room tempc=21.0 5".to_string(),
                r#"hvac,location=home,room=Living\ room on=false,mode="heat" 5"#.to_string(),
            ]
        );
    }

    #[test]
    fn unreachable_device_writes_nothing() {
        assert!(to_points(&Reading::default(), "home", "A", 1).is_empty());
    }
}
