use serde_json::Value;
use std::time::Duration;

pub const HTTP_TIMEOUT: Duration = Duration::from_secs(10);
pub const DEFAULT_REFRESH_MINUTES: u64 = 15;
pub const MIN_REFRESH_MINUTES: u64 = 5;
pub const MAX_REFRESH_MINUTES: u64 = 180;

const FORECAST_BASE: &str = "https://api.open-meteo.com/v1/forecast";
const GEOCODING_BASE: &str = "https://geocoding-api.open-meteo.com/v1/search";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TempUnit {
    Celsius,
    Fahrenheit,
}

impl TempUnit {
    pub fn from_setting(val: Option<&str>) -> Self {
        match val.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("f" | "fahrenheit" | "°f") => Self::Fahrenheit,
            _ => Self::Celsius,
        }
    }

    pub fn convert(self, celsius: f64) -> f64 {
        match self {
            Self::Celsius => celsius,
            Self::Fahrenheit => celsius * 9.0 / 5.0 + 32.0,
        }
    }

    pub fn format_temp(self, celsius: f64) -> String {
        let v = self.convert(celsius).round() as i32;
        match self {
            Self::Celsius => format!("{v}°C"),
            Self::Fahrenheit => format!("{v}°F"),
        }
    }

    pub fn format_short(self, celsius: f64) -> String {
        let v = self.convert(celsius).round() as i32;
        format!("{v}°")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForecastDay {
    Today,
    Tomorrow,
}

impl ForecastDay {
    pub fn from_setting(val: Option<&str>) -> Self {
        match val.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("tomorrow" | "demain") => Self::Tomorrow,
            _ => Self::Today,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DailyForecast {
    pub weather_code: u8,
    pub temp_min_c: f64,
    pub temp_max_c: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WeatherData {
    pub temp_c: f64,
    pub weather_code: u8,
    pub is_day: bool,
    pub today: DailyForecast,
    pub tomorrow: Option<DailyForecast>,
    pub resolved_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GeoResult {
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
}

pub fn clamp_refresh_minutes(raw: Option<u64>) -> u64 {
    raw.unwrap_or(DEFAULT_REFRESH_MINUTES)
        .clamp(MIN_REFRESH_MINUTES, MAX_REFRESH_MINUTES)
}

pub fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn geocoding_url(city: &str, lang: &str) -> String {
    let lang_code = if lang.starts_with("fr") { "fr" } else { "en" };
    format!(
        "{GEOCODING_BASE}?name={}&count=1&language={lang_code}&format=json",
        percent_encode(city.trim())
    )
}

pub fn forecast_url(lat: f64, lon: f64) -> String {
    format!(
        "{FORECAST_BASE}?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,weather_code,is_day&daily=weather_code,temperature_2m_max,temperature_2m_min&forecast_days=2&timezone=auto"
    )
}

pub fn parse_geocoding(raw: &str) -> Result<GeoResult, String> {
    let v: Value = serde_json::from_str(raw).map_err(|e| format!("invalid geocoding json: {e}"))?;
    let first = v["results"]
        .as_array()
        .and_then(|arr| arr.first())
        .ok_or_else(|| "city not found".to_string())?;
    let name = first["name"].as_str().unwrap_or("").trim().to_string();
    let latitude = first["latitude"]
        .as_f64()
        .ok_or_else(|| "missing latitude".to_string())?;
    let longitude = first["longitude"]
        .as_f64()
        .ok_or_else(|| "missing longitude".to_string())?;
    if !latitude.is_finite() || !longitude.is_finite() {
        return Err("non-finite coordinates".into());
    }
    Ok(GeoResult {
        name,
        latitude,
        longitude,
    })
}

pub fn parse_forecast(raw: &str, resolved_name: Option<String>) -> Result<WeatherData, String> {
    let v: Value = serde_json::from_str(raw).map_err(|e| format!("invalid forecast json: {e}"))?;
    let current = &v["current"];
    let temp_c = current["temperature_2m"]
        .as_f64()
        .ok_or_else(|| "missing current.temperature_2m".to_string())?;
    if !temp_c.is_finite() {
        return Err("non-finite temperature".into());
    }
    let weather_code = current["weather_code"]
        .as_u64()
        .and_then(|c| u8::try_from(c).ok())
        .ok_or_else(|| "missing current.weather_code".to_string())?;
    let is_day = current["is_day"].as_u64().unwrap_or(1) != 0;

    let daily = &v["daily"];
    let parse_day = |idx: usize| -> Option<DailyForecast> {
        let code = daily["weather_code"].get(idx)?.as_u64()?;
        let max_c = daily["temperature_2m_max"].get(idx)?.as_f64()?;
        let min_c = daily["temperature_2m_min"].get(idx)?.as_f64()?;
        if !max_c.is_finite() || !min_c.is_finite() {
            return None;
        }
        Some(DailyForecast {
            weather_code: u8::try_from(code).ok()?,
            temp_min_c: min_c,
            temp_max_c: max_c,
        })
    };

    let today = parse_day(0).ok_or_else(|| "missing daily forecast[0]".to_string())?;
    let tomorrow = parse_day(1);

    Ok(WeatherData {
        temp_c,
        weather_code,
        is_day,
        today,
        tomorrow,
        resolved_name,
    })
}

pub fn build_http_client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(HTTP_TIMEOUT)
        .user_agent("NovyDeck-Weather/1.0")
        .build()
        .map_err(|e| format!("http client error: {e}"))
}

pub fn fetch_geocode(
    client: &reqwest::blocking::Client,
    city: &str,
    lang: &str,
) -> Result<GeoResult, String> {
    let url = geocoding_url(city, lang);
    let resp = client
        .get(&url)
        .send()
        .map_err(|e| format!("geocoding request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("geocoding HTTP {}", resp.status().as_u16()));
    }
    let text = resp
        .text()
        .map_err(|e| format!("geocoding body error: {e}"))?;
    parse_geocoding(&text)
}

pub fn fetch_forecast(
    client: &reqwest::blocking::Client,
    lat: f64,
    lon: f64,
    resolved_name: Option<String>,
) -> Result<WeatherData, String> {
    let url = forecast_url(lat, lon);
    let resp = client
        .get(&url)
        .send()
        .map_err(|e| format!("forecast request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("forecast HTTP {}", resp.status().as_u16()));
    }
    let text = resp
        .text()
        .map_err(|e| format!("forecast body error: {e}"))?;
    parse_forecast(&text, resolved_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FORECAST_FIXTURE: &str = r#"{
        "latitude": 48.86,
        "longitude": 2.34,
        "current": {
            "time": "2026-12-21T14:00",
            "temperature_2m": 12.4,
            "weather_code": 61,
            "is_day": 1
        },
        "daily": {
            "time": ["2026-12-21", "2026-12-22"],
            "weather_code": [61, 0],
            "temperature_2m_max": [14.8, 16.2],
            "temperature_2m_min": [7.1, 5.4]
        }
    }"#;

    const GEOCODING_FIXTURE: &str = r#"{
        "results": [
            {
                "id": 2988507,
                "name": "Paris",
                "latitude": 48.85341,
                "longitude": 2.3488
            }
        ]
    }"#;

    #[test]
    fn parse_open_meteo_forecast_fixture() {
        let data = parse_forecast(FORECAST_FIXTURE, Some("Paris".into())).unwrap();
        assert!((data.temp_c - 12.4).abs() < 1e-6);
        assert_eq!(data.weather_code, 61);
        assert!(data.is_day);
        assert_eq!(data.today.weather_code, 61);
        assert!((data.today.temp_min_c - 7.1).abs() < 1e-6);
        assert!((data.today.temp_max_c - 14.8).abs() < 1e-6);
        let tomorrow = data.tomorrow.expect("tomorrow forecast");
        assert_eq!(tomorrow.weather_code, 0);
        assert!((tomorrow.temp_min_c - 5.4).abs() < 1e-6);
        assert!((tomorrow.temp_max_c - 16.2).abs() < 1e-6);
        assert_eq!(data.resolved_name.as_deref(), Some("Paris"));
    }

    #[test]
    fn parse_open_meteo_geocoding_fixture() {
        let geo = parse_geocoding(GEOCODING_FIXTURE).unwrap();
        assert_eq!(geo.name, "Paris");
        assert!((geo.latitude - 48.85341).abs() < 1e-5);
        assert!((geo.longitude - 2.3488).abs() < 1e-5);
    }

    #[test]
    fn fahrenheit_conversion() {
        assert!((TempUnit::Fahrenheit.convert(0.0) - 32.0).abs() < 1e-6);
        assert!((TempUnit::Fahrenheit.convert(100.0) - 212.0).abs() < 1e-6);
        assert!((TempUnit::Fahrenheit.convert(-40.0) - (-40.0)).abs() < 1e-6);
        assert_eq!(TempUnit::Fahrenheit.format_temp(20.0), "68°F");
        assert_eq!(TempUnit::Celsius.format_temp(20.4), "20°C");
        assert_eq!(TempUnit::Fahrenheit.format_short(20.0), "68°");
    }

    #[test]
    fn refresh_interval_clamping() {
        assert_eq!(clamp_refresh_minutes(None), 15);
        assert_eq!(clamp_refresh_minutes(Some(0)), 5);
        assert_eq!(clamp_refresh_minutes(Some(1)), 5);
        assert_eq!(clamp_refresh_minutes(Some(5)), 5);
        assert_eq!(clamp_refresh_minutes(Some(30)), 30);
        assert_eq!(clamp_refresh_minutes(Some(999)), 180);
    }

    #[test]
    fn geocoding_url_encodes_spaces_and_accents() {
        let url = geocoding_url("Saint-Étienne", "fr");
        assert!(url.contains("language=fr"));
        assert!(url.contains("Saint-%C3%89tienne"));
    }
}
