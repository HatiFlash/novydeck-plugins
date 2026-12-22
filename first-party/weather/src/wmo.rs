/// WMO Weather interpretation codes (Open-Meteo) mapped to minimal vector glyphs and single accent color.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherGlyph {
    ClearDay,
    ClearNight,
    PartlyCloudyDay,
    PartlyCloudyNight,
    Cloudy,
    Fog,
    Rain,
    Snow,
    Thunderstorm,
    Offline,
}

/// Palette colors from NovyDeck DA.
pub const BG_BLACK: [u8; 4] = [8, 8, 10, 255]; // #08080A opaque
pub const FG_WHITE: [u8; 3] = [248, 250, 252]; // #F8FAFC
pub const FG_GRAY: [u8; 3] = [139, 147, 163]; // #8B93A3
pub const ACCENT_AMBER: [u8; 3] = [251, 191, 36]; // #FBBF24 sun
pub const ACCENT_BLUE: [u8; 3] = [96, 165, 250]; // #60A5FA rain / cold
pub const ACCENT_RED: [u8; 3] = [248, 113, 113]; // #F87171 thunderstorm / alert

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConditionVisual {
    pub glyph: WeatherGlyph,
    pub accent: Option<[u8; 3]>,
}

/// Maps an Open-Meteo WMO weather code (0..=99) and day/night flag to glyph and at most one accent.
pub fn map_wmo(code: u8, is_day: bool) -> ConditionVisual {
    match code {
        // 0: Clear sky
        0 => {
            if is_day {
                ConditionVisual {
                    glyph: WeatherGlyph::ClearDay,
                    accent: Some(ACCENT_AMBER),
                }
            } else {
                ConditionVisual {
                    glyph: WeatherGlyph::ClearNight,
                    accent: None,
                }
            }
        }
        // 1, 2: Mainly clear, partly cloudy
        1 | 2 => {
            if is_day {
                ConditionVisual {
                    glyph: WeatherGlyph::PartlyCloudyDay,
                    accent: Some(ACCENT_AMBER),
                }
            } else {
                ConditionVisual {
                    glyph: WeatherGlyph::PartlyCloudyNight,
                    accent: None,
                }
            }
        }
        // 3: Overcast
        3 => ConditionVisual {
            glyph: WeatherGlyph::Cloudy,
            accent: None,
        },
        // 45, 48: Fog and depositing rime fog
        45 | 48 => ConditionVisual {
            glyph: WeatherGlyph::Fog,
            accent: None,
        },
        // 51-67, 80-82: Drizzle, freezing drizzle, rain, freezing rain, rain showers
        51 | 53 | 55 | 56 | 57 | 61 | 63 | 65 | 66 | 67 | 80 | 81 | 82 => ConditionVisual {
            glyph: WeatherGlyph::Rain,
            accent: Some(ACCENT_BLUE),
        },
        // 71-77, 85-86: Snow fall, snow grains, snow showers
        71 | 73 | 75 | 77 | 85 | 86 => ConditionVisual {
            glyph: WeatherGlyph::Snow,
            accent: Some(ACCENT_BLUE),
        },
        // 95, 96, 99: Thunderstorm with or without hail
        95 | 96 | 99 => ConditionVisual {
            glyph: WeatherGlyph::Thunderstorm,
            accent: Some(ACCENT_RED),
        },
        // Unknown WMO code: neutral cloud without accent
        _ => ConditionVisual {
            glyph: WeatherGlyph::Cloudy,
            accent: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wmo_clear_day_and_night() {
        assert_eq!(
            map_wmo(0, true),
            ConditionVisual {
                glyph: WeatherGlyph::ClearDay,
                accent: Some(ACCENT_AMBER),
            }
        );
        assert_eq!(
            map_wmo(0, false),
            ConditionVisual {
                glyph: WeatherGlyph::ClearNight,
                accent: None,
            }
        );
    }

    #[test]
    fn wmo_partly_cloudy_and_overcast() {
        assert_eq!(
            map_wmo(2, true),
            ConditionVisual {
                glyph: WeatherGlyph::PartlyCloudyDay,
                accent: Some(ACCENT_AMBER),
            }
        );
        assert_eq!(
            map_wmo(2, false),
            ConditionVisual {
                glyph: WeatherGlyph::PartlyCloudyNight,
                accent: None,
            }
        );
        assert_eq!(
            map_wmo(3, true),
            ConditionVisual {
                glyph: WeatherGlyph::Cloudy,
                accent: None,
            }
        );
    }

    #[test]
    fn wmo_fog_rain_snow_thunderstorm() {
        assert_eq!(map_wmo(45, true).glyph, WeatherGlyph::Fog);
        assert_eq!(map_wmo(45, true).accent, None);

        for code in [51, 61, 65, 80, 82] {
            assert_eq!(
                map_wmo(code, true),
                ConditionVisual {
                    glyph: WeatherGlyph::Rain,
                    accent: Some(ACCENT_BLUE),
                }
            );
        }
        for code in [71, 75, 85, 86] {
            assert_eq!(
                map_wmo(code, true),
                ConditionVisual {
                    glyph: WeatherGlyph::Snow,
                    accent: Some(ACCENT_BLUE),
                }
            );
        }
        for code in [95, 96, 99] {
            assert_eq!(
                map_wmo(code, true),
                ConditionVisual {
                    glyph: WeatherGlyph::Thunderstorm,
                    accent: Some(ACCENT_RED),
                }
            );
        }
    }
}
