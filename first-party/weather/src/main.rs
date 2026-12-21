mod api;
mod render;
mod wmo;

use api::{
    build_http_client, clamp_refresh_minutes, fetch_forecast, fetch_geocode, DailyForecast,
    ForecastDay, GeoResult, TempUnit, WeatherData,
};
use novydeck_sdk::{Client, Event, Plugin};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

const CURRENT_ACTION: &str = "com.novydeck.weather.current";
const FORECAST_ACTION: &str = "com.novydeck.weather.forecast";

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum LocationKey {
    City(String),
    Coords(i32, i32),
}

impl LocationKey {
    fn from_coords(lat: f64, lon: f64) -> Self {
        Self::Coords(
            (lat * 10_000.0).round() as i32,
            (lon * 10_000.0).round() as i32,
        )
    }

    fn coords_f64(&self) -> Option<(f64, f64)> {
        match self {
            Self::Coords(lat, lon) => Some((*lat as f64 / 10_000.0, *lon as f64 / 10_000.0)),
            Self::City(_) => None,
        }
    }
}

#[derive(Debug, Clone)]
struct KeySettings {
    location: Option<LocationKey>,
    city_display: Option<String>,
    unit: TempUnit,
    show_city: bool,
    forecast_day: ForecastDay,
    refresh_interval: Duration,
    language: String,
}

impl KeySettings {
    fn parse(settings: &Value, default_lang: &str) -> Self {
        let mode = settings["locationMode"].as_str().unwrap_or("city");
        let city_raw = settings["city"].as_str().unwrap_or("").trim();
        let lat = parse_coord(&settings["latitude"]).filter(|v| (-90.0..=90.0).contains(v));
        let lon = parse_coord(&settings["longitude"]).filter(|v| (-180.0..=180.0).contains(v));

        let (location, city_display) = if mode == "coords" {
            match (lat, lon) {
                (Some(la), Some(lo)) => (
                    Some(LocationKey::from_coords(la, lo)),
                    (!city_raw.is_empty()).then(|| city_raw.to_string()),
                ),
                _ => (None, None),
            }
        } else if !city_raw.is_empty() {
            (
                Some(LocationKey::City(city_raw.to_lowercase())),
                Some(city_raw.to_string()),
            )
        } else if let (Some(la), Some(lo)) = (lat, lon) {
            (Some(LocationKey::from_coords(la, lo)), None)
        } else {
            (None, None)
        };

        let unit = TempUnit::from_setting(settings["unit"].as_str());
        let show_city = settings["showCity"].as_bool().unwrap_or(true);
        let forecast_day = ForecastDay::from_setting(settings["forecastDay"].as_str());
        let refresh_mins = clamp_refresh_minutes(
            settings["refreshMinutes"]
                .as_u64()
                .or_else(|| settings["refreshMinutes"].as_str()?.parse().ok()),
        );
        let lang = match settings["language"].as_str() {
            Some("fr") => "fr".to_string(),
            Some("en") => "en".to_string(),
            _ => default_lang.to_string(),
        };

        Self {
            location,
            city_display,
            unit,
            show_city,
            forecast_day,
            refresh_interval: Duration::from_secs(refresh_mins * 60),
            language: lang,
        }
    }
}

fn parse_coord(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.trim().replace(',', ".").parse::<f64>().ok())
        .filter(|n| n.is_finite())
}

fn detect_host_language(args: impl IntoIterator<Item = String>) -> String {
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        if arg == "-info" {
            if let Some(raw) = it.next() {
                if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                    if let Some(lang) = val["application"]["language"].as_str() {
                        if lang.to_ascii_lowercase().starts_with("fr") {
                            return "fr".to_string();
                        }
                    }
                }
            }
        }
    }
    "en".to_string()
}

struct KeyState {
    action: String,
    settings: KeySettings,
}

struct CacheEntry {
    data: Option<WeatherData>,
    fetched_at: Instant,
    failed: bool,
}

struct FetchRequest {
    key: LocationKey,
    query_city: Option<String>,
    lang: String,
}

struct FetchResponse {
    key: LocationKey,
    result: Result<WeatherData, String>,
}

struct WeatherPlugin {
    host_lang: String,
    keys: HashMap<String, KeyState>,
    cache: HashMap<LocationKey, CacheEntry>,
    in_flight: HashSet<LocationKey>,
    last_error_logged: HashMap<LocationKey, String>,
    req_tx: Sender<FetchRequest>,
    res_rx: Receiver<FetchResponse>,
    last_tick_check: Option<Instant>,
}

impl WeatherPlugin {
    fn new(host_lang: String) -> Self {
        let (req_tx, req_rx) = mpsc::channel::<FetchRequest>();
        let (res_tx, res_rx) = mpsc::channel::<FetchResponse>();

        thread::spawn(move || {
            let client = build_http_client();
            let mut geo_cache: HashMap<String, GeoResult> = HashMap::new();
            while let Ok(req) = req_rx.recv() {
                let result = match &client {
                    Err(e) => Err(e.clone()),
                    Ok(http) => match &req.key {
                        LocationKey::Coords(_, _) => {
                            let (lat, lon) = req.key.coords_f64().unwrap();
                            fetch_forecast(http, lat, lon, None)
                        }
                        LocationKey::City(normalized) => {
                            let geo_res = if let Some(cached) = geo_cache.get(normalized) {
                                Ok(cached.clone())
                            } else {
                                let query = req.query_city.as_deref().unwrap_or(normalized);
                                match fetch_geocode(http, query, &req.lang) {
                                    Ok(geo) => {
                                        geo_cache.insert(normalized.clone(), geo.clone());
                                        Ok(geo)
                                    }
                                    Err(e) => Err(e),
                                }
                            };
                            match geo_res {
                                Ok(geo) => fetch_forecast(
                                    http,
                                    geo.latitude,
                                    geo.longitude,
                                    Some(geo.name),
                                ),
                                Err(e) => Err(e),
                            }
                        }
                    },
                };
                if res_tx
                    .send(FetchResponse {
                        key: req.key,
                        result,
                    })
                    .is_err()
                {
                    break;
                }
            }
        });

        Self {
            host_lang,
            keys: HashMap::new(),
            cache: HashMap::new(),
            in_flight: HashSet::new(),
            last_error_logged: HashMap::new(),
            req_tx,
            res_rx,
            last_tick_check: None,
        }
    }

    fn request_fetch(
        &mut self,
        key: LocationKey,
        query_city: Option<String>,
        lang: String,
        force: bool,
    ) {
        if self.in_flight.contains(&key) {
            return;
        }
        if force {
            self.last_error_logged.remove(&key);
        }
        self.in_flight.insert(key.clone());
        let _ = self.req_tx.send(FetchRequest {
            key,
            query_city,
            lang,
        });
    }

    fn needs_refresh(&self, key: &LocationKey, interval: Duration) -> bool {
        match self.cache.get(key) {
            None => true,
            Some(entry) => entry.fetched_at.elapsed() >= interval,
        }
    }

    fn draw_context(&self, context: &str, sdk: &mut Client) -> Result<(), String> {
        let Some(state) = self.keys.get(context) else {
            return Ok(());
        };
        let png = match &state.settings.location {
            None => render::render_offline()?,
            Some(loc) => match self.cache.get(loc) {
                Some(entry) if !entry.failed => {
                    if let Some(data) = &entry.data {
                        if state.action == FORECAST_ACTION {
                            let day_data = match state.settings.forecast_day {
                                ForecastDay::Today => &data.today,
                                ForecastDay::Tomorrow => {
                                    data.tomorrow.as_ref().unwrap_or(&data.today)
                                }
                            };
                            render::render_forecast(
                                day_data,
                                state.settings.unit,
                                state.settings.forecast_day,
                                &state.settings.language,
                            )?
                        } else {
                            let city_label = if state.settings.show_city {
                                data.resolved_name
                                    .as_deref()
                                    .or(state.settings.city_display.as_deref())
                            } else {
                                None
                            };
                            render::render_current(data, state.settings.unit, city_label)?
                        }
                    } else {
                        render::render_offline()?
                    }
                }
                _ => render::render_offline()?,
            },
        };
        sdk.image(context, &png)
    }

    fn ensure_location_fresh(&mut self, context: &str, force: bool) {
        let Some(state) = self.keys.get(context) else {
            return;
        };
        let Some(loc) = state.settings.location.clone() else {
            return;
        };
        if force || self.needs_refresh(&loc, state.settings.refresh_interval) {
            let city_query = state.settings.city_display.clone();
            let lang = state.settings.language.clone();
            self.request_fetch(loc, city_query, lang, force);
        }
    }
}

impl Plugin for WeatherPlugin {
    fn event(&mut self, event: Event, sdk: &mut Client) -> Result<(), String> {
        let ctx = event.context.clone();
        match event.name.as_str() {
            "willAppear" => {
                let action = if event.action.is_empty() {
                    CURRENT_ACTION.to_string()
                } else {
                    event.action.clone()
                };
                let settings = KeySettings::parse(event.settings(), &self.host_lang);
                self.keys.insert(ctx.clone(), KeyState { action, settings });
                self.draw_context(&ctx, sdk)?;
                self.ensure_location_fresh(&ctx, false);
            }
            "willDisappear" => {
                self.keys.remove(&ctx);
            }
            "didReceiveSettings" => {
                if let Some(state) = self.keys.get_mut(&ctx) {
                    state.settings = KeySettings::parse(event.settings(), &self.host_lang);
                }
                self.draw_context(&ctx, sdk)?;
                self.ensure_location_fresh(&ctx, false);
            }
            "keyUp" => {
                self.ensure_location_fresh(&ctx, true);
            }
            _ => {}
        }
        Ok(())
    }

    fn tick(&mut self, sdk: &mut Client) -> Result<(), String> {
        let mut updated_locations = Vec::new();
        while let Ok(resp) = self.res_rx.try_recv() {
            self.in_flight.remove(&resp.key);
            match resp.result {
                Ok(data) => {
                    self.last_error_logged.remove(&resp.key);
                    self.cache.insert(
                        resp.key.clone(),
                        CacheEntry {
                            data: Some(data),
                            fetched_at: Instant::now(),
                            failed: false,
                        },
                    );
                }
                Err(err) => {
                    let single_line = err.replace(['\r', '\n'], " ");
                    let should_log = self
                        .last_error_logged
                        .get(&resp.key)
                        .map(|prev| prev != &single_line)
                        .unwrap_or(true);
                    if should_log {
                        let _ = sdk.log(&format!("weather: {single_line}"));
                        self.last_error_logged.insert(resp.key.clone(), single_line);
                    }
                    self.cache.insert(
                        resp.key.clone(),
                        CacheEntry {
                            data: None,
                            fetched_at: Instant::now(),
                            failed: true,
                        },
                    );
                }
            }
            updated_locations.push(resp.key);
        }

        // Never poll or issue requests when no key is visible.
        if self.keys.is_empty() {
            return Ok(());
        }

        if !updated_locations.is_empty() {
            let contexts: Vec<String> = self
                .keys
                .iter()
                .filter(|(_, s)| {
                    s.settings
                        .location
                        .as_ref()
                        .is_some_and(|loc| updated_locations.contains(loc))
                })
                .map(|(ctx, _)| ctx.clone())
                .collect();
            for ctx in contexts {
                self.draw_context(&ctx, sdk)?;
            }
        }

        if self
            .last_tick_check
            .is_some_and(|t| t.elapsed() < Duration::from_secs(5))
        {
            return Ok(());
        }
        self.last_tick_check = Some(Instant::now());

        let to_refresh: Vec<(LocationKey, Option<String>, String)> = self
            .keys
            .values()
            .filter_map(|s| {
                let loc = s.settings.location.as_ref()?;
                if self.needs_refresh(loc, s.settings.refresh_interval) {
                    Some((
                        loc.clone(),
                        s.settings.city_display.clone(),
                        s.settings.language.clone(),
                    ))
                } else {
                    None
                }
            })
            .collect();
        for (loc, city, lang) in to_refresh {
            self.request_fetch(loc, city, lang, false);
        }

        Ok(())
    }
}

fn render_samples(out_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let sunny = WeatherData {
        temp_c: 23.0,
        weather_code: 0,
        is_day: true,
        today: DailyForecast {
            weather_code: 0,
            temp_min_c: 14.0,
            temp_max_c: 24.0,
        },
        tomorrow: Some(DailyForecast {
            weather_code: 61,
            temp_min_c: 11.0,
            temp_max_c: 18.0,
        }),
        resolved_name: Some("Paris".into()),
    };
    let rainy = WeatherData {
        temp_c: 12.0,
        weather_code: 61,
        is_day: true,
        ..sunny.clone()
    };
    let storm = WeatherData {
        temp_c: 16.0,
        weather_code: 95,
        is_day: true,
        ..sunny.clone()
    };
    let files = [
        (
            "weather-current-sunny.png",
            render::render_current(&sunny, TempUnit::Celsius, Some("Paris"))?,
        ),
        (
            "weather-current-rain.png",
            render::render_current(&rainy, TempUnit::Celsius, None)?,
        ),
        (
            "weather-current-storm.png",
            render::render_current(&storm, TempUnit::Fahrenheit, Some("Lyon"))?,
        ),
        (
            "weather-forecast-today.png",
            render::render_forecast(&sunny.today, TempUnit::Celsius, ForecastDay::Today, "fr")?,
        ),
        (
            "weather-forecast-tomorrow.png",
            render::render_forecast(
                sunny.tomorrow.as_ref().unwrap(),
                TempUnit::Celsius,
                ForecastDay::Tomorrow,
                "fr",
            )?,
        ),
        ("weather-offline.png", render::render_offline()?),
    ];
    for (name, bytes) in files {
        fs::write(out_dir.join(name), bytes).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--render-samples") {
        let dir = args.get(1).map(String::as_str).unwrap_or("previews");
        if let Err(e) = render_samples(Path::new(dir)) {
            eprintln!("weather: {e}");
            std::process::exit(1);
        }
        return;
    }
    let host_lang = detect_host_language(args);
    if let Err(e) = novydeck_sdk::run(WeatherPlugin::new(host_lang)) {
        eprintln!("weather: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_language_from_info_arg() {
        let lang = detect_host_language(
            [
                "-port",
                "1234",
                "-info",
                r#"{"application":{"language":"fr"}}"#,
            ]
            .map(str::to_owned),
        );
        assert_eq!(lang, "fr");
    }

    #[test]
    fn settings_parse_city_and_coords_and_min_interval() {
        let s = KeySettings::parse(
            &serde_json::json!({
                "locationMode": "city",
                "city": "Paris",
                "unit": "f",
                "refreshMinutes": 2,
                "forecastDay": "tomorrow"
            }),
            "fr",
        );
        assert_eq!(s.location, Some(LocationKey::City("paris".into())));
        assert_eq!(s.unit, TempUnit::Fahrenheit);
        assert_eq!(s.refresh_interval, Duration::from_secs(5 * 60));
        assert_eq!(s.forecast_day, ForecastDay::Tomorrow);
        assert_eq!(s.language, "fr");

        let s2 = KeySettings::parse(
            &serde_json::json!({
                "locationMode": "coords",
                "latitude": "48.8566",
                "longitude": "2.3522"
            }),
            "en",
        );
        assert_eq!(s2.location, Some(LocationKey::Coords(488566, 23522)));
        assert_eq!(s2.refresh_interval, Duration::from_secs(15 * 60));
    }
}
