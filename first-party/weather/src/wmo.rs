//! Codes météo de l'OMM (Open-Meteo) traduits en ciels.
use novydeck_sdk::faces::Sky;

pub fn sky(code: u8, is_day: bool) -> Sky {
    match (code, is_day) {
        (0, true) => Sky::ClearDay,
        (0, false) => Sky::ClearNight,
        (1 | 2, true) => Sky::PartlyDay,
        (1 | 2, false) => Sky::PartlyNight,
        (45 | 48, _) => Sky::Fog,
        (51 | 53 | 55 | 56 | 57 | 61 | 63 | 65 | 66 | 67 | 80 | 81 | 82, _) => Sky::Rain,
        (71 | 73 | 75 | 77 | 85 | 86, _) => Sky::Snow,
        (95 | 96 | 99, _) => Sky::Storm,
        // 3 : couvert. Un code inconnu reste neutre.
        _ => Sky::Cloudy,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_and_partly_cloudy_follow_the_day() {
        assert_eq!(sky(0, true), Sky::ClearDay);
        assert_eq!(sky(0, false), Sky::ClearNight);
        assert_eq!(sky(2, true), Sky::PartlyDay);
        assert_eq!(sky(2, false), Sky::PartlyNight);
        assert_eq!(sky(3, true), Sky::Cloudy);
        assert_eq!(sky(42, true), Sky::Cloudy);
    }

    #[test]
    fn fog_rain_snow_and_storms() {
        assert_eq!(sky(45, true), Sky::Fog);
        for code in [51, 61, 65, 80, 82] {
            assert_eq!(sky(code, true), Sky::Rain);
        }
        for code in [71, 75, 85, 86] {
            assert_eq!(sky(code, false), Sky::Snow);
        }
        for code in [95, 96, 99] {
            assert_eq!(sky(code, true), Sky::Storm);
        }
    }
}
