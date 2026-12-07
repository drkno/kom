//! Turns the gauge's running rain total into the rain since the last reading.
//!
//! Ecowitt gateways report `totalrainin`, a running total that can go back to
//! zero at any time (cleared in the app, a new year, the gateway restarting).
//! Summing per-reading amounts is simple and correct for any window, so each
//! upload also gets `rainmm`: how much the total rose since the previous one.

use std::path::{Path, PathBuf};

/// The total moves in steps of the gauge's resolution (0.1 mm or more); a
/// smaller fall is rounding, not a reset.
const RESET_TOLERANCE_MM: f64 = 0.01;

/// Rain between two readings of the running total. Where it fell, it was
/// reset and has counted up from zero since, so all of `total` is new rain.
pub fn rain_since(previous: f64, total: f64) -> f64 {
    if previous - total > RESET_TOLERANCE_MM {
        total
    } else {
        (total - previous).max(0.0)
    }
}

/// The last running total seen, kept in `path` (if set) so the rain across a
/// restart isn't lost.
pub struct RainCounter {
    last: Option<f64>,
    path: Option<PathBuf>,
}

impl RainCounter {
    /// Starts from the total saved in `path`. A missing or unreadable file
    /// starts afresh: the first reading then has nothing to compare with.
    pub fn load(path: Option<PathBuf>) -> Self {
        let last = path.as_deref().and_then(|path| match std::fs::read_to_string(path) {
            Ok(text) => match text.trim().parse::<f64>() {
                Ok(total) if total.is_finite() => Some(total),
                _ => {
                    tracing::warn!(path = %path.display(), "rain state file is not a number; starting afresh");
                    None
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => {
                tracing::warn!(path = %path.display(), "can't read rain state file: {e}");
                None
            }
        });
        Self { last, path }
    }

    /// Rain since the previous reading, or `None` for the first one.
    pub fn next(&mut self, total: f64) -> Option<f64> {
        let rain = self.last.map(|previous| rain_since(previous, total));
        if self.last != Some(total) {
            self.last = Some(total);
            if let Some(path) = &self.path
                && let Err(e) = save(path, total)
            {
                tracing::warn!(path = %path.display(), "can't save rain state: {e}");
            }
        }
        rain
    }
}

/// Replaces the file in one step, so a crash can't leave half a number.
fn save(path: &Path, total: f64) -> std::io::Result<()> {
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    std::fs::write(&temporary, format!("{total}\n"))?;
    std::fs::rename(&temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_rises_and_restarts_after_a_reset() {
        assert_eq!(rain_since(10.0, 12.5), 2.5);
        assert_eq!(rain_since(10.0, 10.0), 0.0);
        // Reset to zero, then 1.2 mm counted since.
        assert_eq!(rain_since(127.2, 1.2), 1.2);
        assert_eq!(rain_since(127.2, 0.0), 0.0);
        // Rounding noise is neither rain nor a reset.
        assert_eq!(rain_since(3.6068, 3.6067999999999993), 0.0);
    }

    #[test]
    fn remembers_the_total_across_restarts() {
        let dir = std::env::temp_dir().join(format!("kom-rain-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rain");
        let _ = std::fs::remove_file(&path);

        let mut counter = RainCounter::load(Some(path.clone()));
        assert_eq!(counter.next(5.0), None);
        assert_eq!(counter.next(5.3), Some(5.3 - 5.0));
        drop(counter);

        let mut counter = RainCounter::load(Some(path.clone()));
        assert_eq!(counter.next(6.0), Some(6.0 - 5.3));
        assert_eq!(counter.next(0.2), Some(0.2));

        std::fs::write(&path, "rubbish").unwrap();
        assert_eq!(RainCounter::load(Some(path.clone())).next(1.0), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn without_a_file_it_only_remembers_in_memory() {
        let mut counter = RainCounter::load(None);
        assert_eq!(counter.next(1.0), None);
        assert_eq!(counter.next(1.5), Some(0.5));
    }
}
