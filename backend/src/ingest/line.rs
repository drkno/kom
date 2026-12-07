//! InfluxDB line protocol: `measurement,tag=v field=1.5,other="s" <ns>`.

use std::fmt::Write;

#[derive(Debug, Clone, PartialEq)]
pub enum FieldValue {
    Float(f64),
    Bool(bool),
    Text(String),
}

/// One point, built up then rendered with [`Point::to_line`].
#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    measurement: String,
    tags: Vec<(String, String)>,
    fields: Vec<(String, FieldValue)>,
    timestamp_ns: i128,
}

impl Point {
    pub fn new(measurement: &str, timestamp_ns: i128) -> Self {
        Self {
            measurement: measurement.to_string(),
            tags: Vec::new(),
            fields: Vec::new(),
            timestamp_ns,
        }
    }

    /// Empty tag values are skipped: Influx rejects them.
    pub fn tag(mut self, key: &str, value: &str) -> Self {
        if !key.is_empty() && !value.is_empty() {
            self.tags.push((key.to_string(), value.to_string()));
        }
        self
    }

    /// Non-finite floats are skipped: line protocol has no NaN or infinity.
    pub fn field(mut self, key: &str, value: FieldValue) -> Self {
        if key.is_empty() || matches!(value, FieldValue::Float(v) if !v.is_finite()) {
            return self;
        }
        self.fields.push((key.to_string(), value));
        self
    }

    pub fn float(self, key: &str, value: f64) -> Self {
        self.field(key, FieldValue::Float(value))
    }

    pub fn has_fields(&self) -> bool {
        !self.fields.is_empty()
    }

    pub fn fields(&self) -> &[(String, FieldValue)] {
        &self.fields
    }

    pub fn tags(&self) -> &[(String, String)] {
        &self.tags
    }

    pub fn measurement(&self) -> &str {
        &self.measurement
    }

    /// Renders the point. Tags are sorted, as Influx recommends.
    pub fn to_line(&self) -> String {
        let mut line = escape(&self.measurement, &[',', ' ', '\\']);
        let mut tags = self.tags.clone();
        tags.sort();
        for (key, value) in &tags {
            let _ = write!(line, ",{}={}", escape_key(key), escape_key(value));
        }
        for (i, (key, value)) in self.fields.iter().enumerate() {
            line.push(if i == 0 { ' ' } else { ',' });
            line.push_str(&escape_key(key));
            line.push('=');
            match value {
                FieldValue::Float(v) => {
                    // `{:?}` always keeps a decimal point or exponent, so a
                    // whole number is still sent as a float, never an integer.
                    let _ = write!(line, "{v:?}");
                }
                FieldValue::Bool(b) => line.push_str(if *b { "true" } else { "false" }),
                FieldValue::Text(s) => {
                    let _ = write!(line, "\"{}\"", escape(s, &['"', '\\']));
                }
            }
        }
        let _ = write!(line, " {}", self.timestamp_ns);
        line
    }
}

fn escape_key(s: &str) -> String {
    escape(s, &[',', '=', ' ', '\\'])
}

fn escape(s: &str, special: &[char]) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        // Line breaks would end the point early; nothing legitimate sends them.
        if c == '\n' || c == '\r' {
            continue;
        }
        if special.contains(&c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Nanoseconds since the Unix epoch.
pub fn now_ns() -> i128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as i128)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_escaped_point() {
        let line = Point::new("indoor", 1_700_000_000_000_000_000)
            .tag("room", "Living room")
            .tag("location", "home,1")
            .float("tempc", 28.0)
            .field("mode", FieldValue::Text("say \"hi\"".into()))
            .field("on", FieldValue::Bool(true))
            .to_line();
        assert_eq!(
            line,
            r#"indoor,location=home\,1,room=Living\ room tempc=28.0,mode="say \"hi\"",on=true 1700000000000000000"#
        );
    }

    #[test]
    fn skips_empty_tags_and_non_finite_fields() {
        let point = Point::new("weather", 1)
            .tag("model", "")
            .float("a", f64::NAN)
            .float("b", 1.5);
        assert_eq!(point.to_line(), "weather b=1.5 1");
    }

    #[test]
    fn escapes_trailing_backslashes() {
        let line = Point::new("m", 1)
            .tag("t", "a\\")
            .float("f\\", 1.0)
            .to_line();
        assert_eq!(line, r"m,t=a\\ f\\=1.0 1");
    }

    #[test]
    fn strips_line_breaks() {
        let line = Point::new("m", 1)
            .tag("t", "a\nb")
            .float("f", 1.0)
            .to_line();
        assert_eq!(line, "m,t=ab f=1.0 1");
    }
}
