mod api;
mod render;
mod wmo;

use api::{
    build_http_client, clamp_refresh_minutes, fetch_forecast, fetch_geocode, ForecastDay,
    GeoResult, TempUnit, WeatherData,
};
use novydeck_sdk::{Client, Event, Plugin};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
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

/// La scène s'anime par moments : le ciel vit, l'ordinateur se repose.
const SCENE: Duration = Duration::from_secs(6);
const PAUSE: Duration = Duration::from_secs(18);

struct KeyState {
    action: String,
    settings: KeySettings,
    /// Début de l'animation en cours, puis de la pause qui la suit.
    scene: Instant,
    dirty: bool,
}
impl KeyState {
    fn new(action: String, settings: KeySettings) -> Self {
        Self {
            action,
            settings,
            scene: Instant::now(),
            dirty: true,
        }
    }
    fn restart(&mut self) {
        self.scene = Instant::now();
        self.dirty = true;
    }
}
/// Après un échec, un nouvel essai suit bientôt, sans attendre toute la période.
const RETRY: Duration = Duration::from_secs(60);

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
            Some(entry) if entry.failed => entry.fetched_at.elapsed() >= RETRY.min(interval),
            Some(entry) => entry.fetched_at.elapsed() >= interval,
        }
    }

    /// Ciel, valeur et légende d'une touche.
    fn view(&self, state: &KeyState) -> render::View {
        let settings = &state.settings;
        let Some(location) = &settings.location else {
            return render::to_set_up(&settings.language);
        };
        let Some(entry) = self.cache.get(location) else {
            return render::loading(&settings.language);
        };
        // Une coupure du réseau garde la dernière météo connue.
        let Some(data) = &entry.data else {
            return render::offline(&settings.language);
        };
        if state.action == FORECAST_ACTION {
            let day = match settings.forecast_day {
                ForecastDay::Today => &data.today,
                ForecastDay::Tomorrow => data.tomorrow.as_ref().unwrap_or(&data.today),
            };
            return render::forecast(
                day,
                settings.unit,
                settings.forecast_day,
                &settings.language,
            );
        }
        let city = data
            .resolved_name
            .as_deref()
            .or(settings.city_display.as_deref())
            .filter(|_| settings.show_city);
        render::current(data, settings.unit, city)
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
    fn event(&mut self, event: Event, _sdk: &mut Client) -> Result<(), String> {
        let ctx = event.context.clone();
        match event.name.as_str() {
            "willAppear" => {
                let action = if event.action.is_empty() {
                    CURRENT_ACTION.to_string()
                } else {
                    event.action.clone()
                };
                let settings = KeySettings::parse(event.settings(), &self.host_lang);
                self.keys
                    .insert(ctx.clone(), KeyState::new(action, settings));
                self.ensure_location_fresh(&ctx, false);
            }
            "willDisappear" => {
                self.keys.remove(&ctx);
            }
            "didReceiveSettings" => {
                if let Some(state) = self.keys.get_mut(&ctx) {
                    state.settings = KeySettings::parse(event.settings(), &self.host_lang);
                    state.restart();
                }
                self.ensure_location_fresh(&ctx, false);
            }
            "keyUp" => {
                if let Some(state) = self.keys.get_mut(&ctx) {
                    state.restart();
                }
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
                    let entry = self.cache.entry(resp.key.clone()).or_insert(CacheEntry {
                        data: None,
                        fetched_at: Instant::now(),
                        failed: true,
                    });
                    entry.fetched_at = Instant::now();
                    entry.failed = true;
                }
            }
            updated_locations.push(resp.key);
        }

        // Never poll or issue requests when no key is visible.
        if self.keys.is_empty() {
            return Ok(());
        }

        for state in self.keys.values_mut() {
            if let Some(location) = &state.settings.location {
                if updated_locations.contains(location) {
                    state.restart();
                }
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

    fn frame(&mut self, sdk: &mut Client) -> Result<bool, String> {
        let motion = novydeck_sdk::face::motion();
        let mut playing = false;
        let mut images = Vec::new();
        for (ctx, state) in &self.keys {
            let t = state.scene.elapsed();
            let moving = motion && t < SCENE;
            playing |= moving;
            if moving || state.dirty {
                images.push((ctx.clone(), self.view(state).draw(t.as_secs_f32())?));
            }
        }
        for state in self.keys.values_mut() {
            state.dirty = false;
            if motion && state.scene.elapsed() >= SCENE + PAUSE {
                state.scene = Instant::now();
            }
        }
        for (ctx, png) in images {
            sdk.image(&ctx, &png)?;
        }
        Ok(playing)
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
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
