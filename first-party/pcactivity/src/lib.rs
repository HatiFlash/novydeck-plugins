//! Pure sampling logic. Windows calls are made only by the thin platform adapter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Media {
    Playing,
    Paused,
    Unknown,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Focus {
    None,
    Window {
        rect: Rect,
        monitor: Rect,
        exclusive: bool,
        media: Media,
        /// Foreground executable path, when process lookup succeeds.
        process: Option<String>,
    },
}

pub trait Sensors {
    /// Both ticks originate from the same Windows session; None on failure, wake or session change.
    fn input_ticks(&mut self) -> Option<(u64, u32)>;
    /// Success with None means no connected gamepad; failure means unknown.
    fn packets(&mut self) -> Result<[Option<u32>; 4], ()>;
    fn focus(&mut self) -> Focus;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snapshot {
    pub idle: Option<f64>,
    pub gamepad: Option<f64>,
    pub game: Option<bool>,
    pub video: Option<bool>,
}

/// Finite age reported when XInput succeeds with no controller connected or no packet change yet.
/// Any condition `gamepad.recent_seconds < N` (with `N < 86400`) evaluates to `false`, not `unknown`.
pub const GAMEPAD_IDLE_SENTINEL_SECONDS: f64 = 86_400.0;

/// Global plugin preferences: executable basenames (case insensitive). Empty lists use defaults.
#[derive(Clone, Debug)]
pub struct ClassificationSettings {
    pub non_games: Vec<String>,
    pub games: Vec<String>,
}
impl Default for ClassificationSettings {
    fn default() -> Self {
        Self {
            non_games: [
                "chrome.exe",
                "msedge.exe",
                "firefox.exe",
                "brave.exe",
                "opera.exe",
                "vivaldi.exe",
                "vlc.exe",
                "mpv.exe",
                "wmplayer.exe",
                "potplayer.exe",
                "discord.exe",
                "notepad.exe",
                "explorer.exe",
                "applicationframehost.exe",
                "shellexperiencehost.exe",
                "steam.exe",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            games: Vec::new(),
        }
    }
}
fn basename(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

#[derive(Default)]
pub struct Observer {
    packets: [Option<u32>; 4],
    last_change: Option<u64>,
    last_tick: Option<u64>,
    settings: ClassificationSettings,
}
impl Observer {
    pub fn set_settings(&mut self, settings: ClassificationSettings) {
        self.settings = settings;
    }
    /// Clears cached controller history (e.g. on host reconnect or session invalidation).
    pub fn reset(&mut self) {
        self.packets = [None; 4];
        self.last_change = None;
        self.last_tick = None;
    }

    pub fn sample(&mut self, sensor: &mut impl Sensors, now_ms: u64) -> Snapshot {
        if self
            .last_tick
            .is_some_and(|prev| now_ms < prev || now_ms - prev > 30_000)
        {
            self.last_change = None;
            self.packets = [None; 4];
        }
        self.last_tick = Some(now_ms);

        let idle = sensor.input_ticks().and_then(|(now, last)| {
            // LASTINPUTINFO uses a wrapping 32-bit tick, while GetTickCount64 survives wrap.
            let age_ms = (now as u32).wrapping_sub(last) as u64;
            (age_ms <= 86_400_000 && now >= age_ms).then_some((age_ms / 1000) as f64)
        });
        let gamepad = match sensor.packets() {
            Err(()) => {
                self.last_change = None;
                self.packets = [None; 4];
                None
            }
            Ok(packets) => {
                for (prev, next) in self.packets.iter_mut().zip(packets) {
                    if let Some(packet) = next {
                        if prev.is_some_and(|old| old != packet) {
                            self.last_change = Some(now_ms);
                        }
                    }
                    *prev = next;
                }
                Some(
                    self.last_change
                        .map_or(GAMEPAD_IDLE_SENTINEL_SECONDS, |time| {
                            (now_ms - time) as f64 / 1000.0
                        }),
                )
            }
        };
        let (game, video) = classify_with_settings(sensor.focus(), &self.settings);
        Snapshot {
            idle,
            gamepad,
            game,
            video,
        }
    }
}

pub fn classify(focus: Focus) -> (Option<bool>, Option<bool>) {
    classify_with_settings(focus, &ClassificationSettings::default())
}

pub fn classify_with_settings(
    focus: Focus,
    settings: &ClassificationSettings,
) -> (Option<bool>, Option<bool>) {
    match focus {
        Focus::None => (None, None),
        Focus::Window {
            rect,
            monitor,
            exclusive,
            media,
            process,
        } => {
            let fullscreen = rect.left <= monitor.left + 2
                && rect.top <= monitor.top + 2
                && rect.right >= monitor.right - 2
                && rect.bottom >= monitor.bottom - 2
                && monitor.right > monitor.left
                && monitor.bottom > monitor.top;
            if !fullscreen {
                return (Some(false), Some(false));
            }
            let game = match process.as_deref().map(basename) {
                Some(exe)
                    if settings
                        .games
                        .iter()
                        .any(|item| item.eq_ignore_ascii_case(exe)) =>
                {
                    Some(true)
                }
                Some(exe)
                    if settings
                        .non_games
                        .iter()
                        .any(|item| item.eq_ignore_ascii_case(exe)) =>
                {
                    Some(false)
                }
                _ if exclusive => Some(true),
                _ => None,
            };
            let video = match media {
                Media::Playing => Some(true),
                Media::Paused => Some(false),
                Media::Unknown => None,
            };
            (game, video)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Mock {
        ticks: Option<(u64, u32)>,
        packets: Result<[Option<u32>; 4], ()>,
        focus: Focus,
    }
    impl Sensors for Mock {
        fn input_ticks(&mut self) -> Option<(u64, u32)> {
            self.ticks
        }
        fn packets(&mut self) -> Result<[Option<u32>; 4], ()> {
            self.packets
        }
        fn focus(&mut self) -> Focus {
            self.focus.clone()
        }
    }
    fn mock() -> Mock {
        Mock {
            ticks: Some((70_000, 69_000)),
            packets: Ok([Some(8), None, None, None]),
            focus: Focus::None,
        }
    }
    #[test]
    fn gamepad_is_not_active_on_connect_only_on_packet_change() {
        let mut o = Observer::default();
        let mut s = mock();
        assert_eq!(o.sample(&mut s, 1000).gamepad, Some(86400.0));
        s.packets = Ok([Some(9), None, None, None]);
        assert_eq!(o.sample(&mut s, 2000).gamepad, Some(0.0));
        assert_eq!(o.sample(&mut s, 4000).gamepad, Some(2.0));
        s.packets = Err(());
        assert_eq!(o.sample(&mut s, 5000).gamepad, None);
        s.packets = Ok([Some(9), None, None, None]);
        assert_eq!(o.sample(&mut s, 40_000).gamepad, Some(86400.0));
    }
    #[test]
    fn idle_wrap_and_wake() {
        let mut o = Observer::default();
        let mut s = mock();
        s.ticks = Some((0x1_0000_0500, 0xffff_ff00));
        assert_eq!(o.sample(&mut s, 0).idle, Some(1.0));
        s.ticks = Some((200_000_000, 0));
        assert_eq!(o.sample(&mut s, 1000).idle, None);
        s.ticks = None;
        assert_eq!(o.sample(&mut s, 2000).idle, None);
    }
    #[test]
    fn fullscreen_uses_monitor_not_virtual_desktop_and_unknown_when_ambiguous() {
        let display = Rect {
            left: 1920,
            top: 0,
            right: 3840,
            bottom: 1080,
        };
        let window = Focus::Window {
            rect: display,
            monitor: display,
            exclusive: false,
            media: Media::Unknown,
            process: None,
        };
        assert_eq!(classify(window), (None, None));
        let video = Focus::Window {
            rect: display,
            monitor: display,
            exclusive: false,
            media: Media::Playing,
            process: None,
        };
        assert_eq!(classify(video), (None, Some(true)));
        let game = Focus::Window {
            rect: display,
            monitor: display,
            exclusive: true,
            media: Media::Unknown,
            process: None,
        };
        assert_eq!(classify(game), (Some(true), None));
        let normal = Focus::Window {
            rect: Rect {
                right: 3000,
                ..display
            },
            monitor: display,
            exclusive: false,
            media: Media::Unknown,
            process: None,
        };
        assert_eq!(classify(normal), (Some(false), Some(false)));
    }

    #[test]
    fn fullscreen_identity_and_media_session_are_process_scoped() {
        let monitor = Rect {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        let browser = Focus::Window {
            rect: monitor,
            monitor,
            exclusive: false,
            media: Media::Paused,
            process: Some("C:\\Program Files\\Google\\Chrome\\chrome.exe".into()),
        };
        assert_eq!(classify(browser), (Some(false), Some(false)));
        let game = Focus::Window {
            rect: monitor,
            monitor,
            exclusive: false,
            media: Media::Unknown,
            process: Some("game.exe".into()),
        };
        assert_eq!(classify(game.clone()), (None, None));
        let mut settings = ClassificationSettings::default();
        settings.games.push("GAME.EXE".into());
        assert_eq!(classify_with_settings(game, &settings), (Some(true), None));
        let notepad = Focus::Window {
            rect: monitor,
            monitor,
            exclusive: false,
            media: Media::Unknown,
            process: Some("C:\\Windows\\System32\\notepad.exe".into()),
        };
        assert_eq!(classify(notepad.clone()), (Some(false), None));
        let Focus::Window { process, .. } = notepad else {
            unreachable!()
        };
        assert_eq!(
            classify(Focus::Window {
                rect: monitor,
                monitor,
                exclusive: true,
                media: Media::Unknown,
                process,
            }),
            (Some(false), None)
        );
        let movie = Focus::Window {
            rect: monitor,
            monitor,
            exclusive: false,
            media: Media::Playing,
            process: Some("chrome.exe".into()),
        };
        assert_eq!(classify(movie), (Some(false), Some(true)));
    }

    #[test]
    fn settings_override_and_unknown_process_are_deterministic() {
        let monitor = Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let focus = |process: Option<&str>, exclusive| Focus::Window {
            rect: monitor,
            monitor,
            exclusive,
            media: Media::Paused,
            process: process.map(str::to_owned),
        };
        let mut settings = ClassificationSettings::default();
        settings.games.push("CHROME.EXE".into());
        settings.non_games.push("game.exe".into());
        assert_eq!(
            classify_with_settings(focus(Some("chrome.exe"), false), &settings),
            (Some(true), Some(false))
        );
        assert_eq!(
            classify_with_settings(focus(Some("game.exe"), true), &settings),
            (Some(false), Some(false))
        );
        assert_eq!(
            classify_with_settings(focus(None, false), &settings),
            (None, Some(false))
        );
        assert_eq!(
            classify_with_settings(focus(None, true), &settings),
            (Some(true), Some(false))
        );
    }

    #[test]
    fn gamepad_absent_reports_finite_sentinel_not_unknown() {
        let mut o = Observer::default();
        let mut s = mock();
        s.packets = Ok([None, None, None, None]);
        let snap = o.sample(&mut s, 1000);
        assert_eq!(snap.gamepad, Some(GAMEPAD_IDLE_SENTINEL_SECONDS));
        let msg = novydeck_sdk::plugin_state_message(
            "gamepad.recent_seconds",
            "",
            snap.gamepad.map(novydeck_sdk::PluginStateValue::Number),
            "2026-12-06T21:40:00Z",
        )
        .unwrap();
        assert_eq!(msg["payload"]["status"], "known");
        assert_eq!(msg["payload"]["value"], GAMEPAD_IDLE_SENTINEL_SECONDS);
    }

    #[test]
    fn gamepad_multiple_controllers_wrap_and_disconnect() {
        let mut o = Observer::default();
        let mut s = mock();
        // Two controllers connected at start: no packet change yet -> sentinel.
        s.packets = Ok([Some(10), None, Some(u32::MAX), None]);
        assert_eq!(
            o.sample(&mut s, 1000).gamepad,
            Some(GAMEPAD_IDLE_SENTINEL_SECONDS)
        );
        // Controller on port 2 wraps dwPacketNumber u32::MAX -> 0 -> active!
        s.packets = Ok([Some(10), None, Some(0), None]);
        assert_eq!(o.sample(&mut s, 2000).gamepad, Some(0.0));
        // Port 3 connects while port 2 is idle -> connecting alone does not reset age.
        s.packets = Ok([Some(10), None, Some(0), Some(42)]);
        assert_eq!(o.sample(&mut s, 5000).gamepad, Some(3.0));
        // Port 2 disconnects -> disconnecting alone does not reset age.
        s.packets = Ok([Some(10), None, None, Some(42)]);
        assert_eq!(o.sample(&mut s, 7000).gamepad, Some(5.0));
        // Port 3 changes packet -> resets age to 0.
        s.packets = Ok([Some(10), None, None, Some(43)]);
        assert_eq!(o.sample(&mut s, 8000).gamepad, Some(0.0));
        // Port 2 reconnects with a different packet -> reconnect alone does not reset age.
        s.packets = Ok([Some(10), None, Some(99), Some(43)]);
        assert_eq!(o.sample(&mut s, 10_000).gamepad, Some(2.0));
    }

    #[test]
    fn gamepad_error_resets_history_and_publishes_unknown() {
        let mut o = Observer::default();
        let mut s = mock();
        s.packets = Ok([Some(1), None, None, None]);
        o.sample(&mut s, 1000);
        s.packets = Ok([Some(2), None, None, None]);
        assert_eq!(o.sample(&mut s, 2000).gamepad, Some(0.0));
        // Transient XInput error -> unknown and clears history.
        s.packets = Err(());
        let err_snap = o.sample(&mut s, 3000);
        assert_eq!(err_snap.gamepad, None);
        let msg = novydeck_sdk::plugin_state_message(
            "gamepad.recent_seconds",
            "",
            err_snap.gamepad.map(novydeck_sdk::PluginStateValue::Number),
            "2026-12-06T21:40:00Z",
        )
        .unwrap();
        assert_eq!(msg["payload"]["status"], "unknown");
        assert!(msg["payload"]["value"].is_null());
        // Recovery 1s later with a new packet number must not claim stale activity.
        s.packets = Ok([Some(5), None, None, None]);
        assert_eq!(
            o.sample(&mut s, 4000).gamepad,
            Some(GAMEPAD_IDLE_SENTINEL_SECONDS)
        );
    }

    #[test]
    fn idle_boundaries_and_reset() {
        let mut o = Observer::default();
        let mut s = mock();
        // Active right now (0 ms).
        s.ticks = Some((50_000, 50_000));
        assert_eq!(o.sample(&mut s, 1000).idle, Some(0.0));
        // Exact 24h boundary.
        s.ticks = Some((90_000_000, 90_000_000 - 86_400_000));
        assert_eq!(o.sample(&mut s, 2000).idle, Some(86_400.0));
        // Just over 24h -> unknown.
        s.ticks = Some((90_000_000, 90_000_000 - 86_400_001));
        assert_eq!(o.sample(&mut s, 3000).idle, None);
        // Last input ahead of now (negative wrap) -> unknown.
        s.ticks = Some((50_000, 50_005));
        assert_eq!(o.sample(&mut s, 4000).idle, None);
        // Reset clears gamepad history.
        s.packets = Ok([Some(1), None, None, None]);
        o.sample(&mut s, 5000);
        s.packets = Ok([Some(2), None, None, None]);
        assert_eq!(o.sample(&mut s, 6000).gamepad, Some(0.0));
        o.reset();
        assert_eq!(
            o.sample(&mut s, 7000).gamepad,
            Some(GAMEPAD_IDLE_SENTINEL_SECONDS)
        );
    }
}
