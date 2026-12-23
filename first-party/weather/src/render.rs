use crate::api::{DailyForecast, ForecastDay, TempUnit, WeatherData};
use crate::wmo::sky;
use novydeck_sdk::faces::{self, Sky};

/// Ce que montre une touche ; la même scène, quel que soit l'instant dessiné.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub sky: Sky,
    pub value: String,
    pub small: String,
}
impl View {
    fn new(sky: Sky, value: impl Into<String>, small: impl Into<String>) -> Self {
        Self {
            sky,
            value: value.into(),
            small: small.into(),
        }
    }
    pub fn draw(&self, seconds: f32) -> Result<Vec<u8>, String> {
        faces::weather(self.sky, &self.value, &self.small, seconds).png()
    }
}
fn text(lang: &str, fr: &'static str, en: &'static str) -> &'static str {
    if lang.starts_with("fr") {
        fr
    } else {
        en
    }
}

pub fn current(data: &WeatherData, unit: TempUnit, city: Option<&str>) -> View {
    let small = city.map(str::trim).unwrap_or_default();
    View::new(
        sky(data.weather_code, data.is_day),
        unit.format_temp(data.temp_c),
        small,
    )
}
pub fn forecast(day_data: &DailyForecast, unit: TempUnit, day: ForecastDay, lang: &str) -> View {
    let value = format!(
        "{} / {}",
        unit.format_short(day_data.temp_min_c),
        unit.format_short(day_data.temp_max_c)
    );
    let small = match day {
        ForecastDay::Today => text(lang, "Aujourd'hui", "Today"),
        ForecastDay::Tomorrow => text(lang, "Demain", "Tomorrow"),
    };
    View::new(sky(day_data.weather_code, true), value, small)
}
pub fn offline(lang: &str) -> View {
    View::new(Sky::Offline, "—", text(lang, "Hors ligne", "Offline"))
}
pub fn loading(lang: &str) -> View {
    View::new(Sky::Cloudy, "…", text(lang, "Chargement", "Loading"))
}
pub fn to_set_up(lang: &str) -> View {
    View::new(
        Sky::PartlyDay,
        "—",
        text(lang, "Choisir une ville", "Pick a city"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_data(code: u8, is_day: bool) -> WeatherData {
        WeatherData {
            temp_c: 21.4,
            weather_code: code,
            is_day,
            today: DailyForecast {
                weather_code: code,
                temp_min_c: 12.0,
                temp_max_c: 23.0,
            },
            tomorrow: Some(DailyForecast {
                weather_code: 61,
                temp_min_c: 9.0,
                temp_max_c: 17.0,
            }),
            resolved_name: Some("Paris".into()),
        }
    }

    #[test]
    fn every_view_fills_an_opaque_key() {
        let data = sample_data(0, true);
        for view in [
            current(&data, TempUnit::Celsius, Some("Paris")),
            forecast(&data.today, TempUnit::Fahrenheit, ForecastDay::Today, "fr"),
            offline("fr"),
            loading("en"),
            to_set_up("fr"),
        ] {
            let png = view.draw(0.4).unwrap();
            let image = image::load_from_memory(&png).unwrap().to_rgba8();
            assert_eq!(image.dimensions(), (144, 144));
            assert!(image.pixels().all(|p| p[3] == 255));
        }
    }

    #[test]
    fn labels_follow_the_language_and_the_day() {
        let data = sample_data(61, true);
        let tomorrow = data.tomorrow.unwrap();
        let view = |day, lang| forecast(&tomorrow, TempUnit::Celsius, day, lang);
        assert_eq!(view(ForecastDay::Tomorrow, "fr").small, "Demain");
        assert_eq!(view(ForecastDay::Today, "en").small, "Today");
        assert_eq!(view(ForecastDay::Today, "fr").sky, Sky::Rain);
    }
}
