use novydeck_pcactivity::{ClassificationSettings, Focus, Observer, Sensors, Snapshot};
use novydeck_sdk::{Client, Event, Plugin, PluginStateValue};
use std::time::{Duration, Instant};

#[cfg(windows)]
mod platform {
    use super::*;
    use novydeck_pcactivity::{Media, Rect};
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_DEVICE_NOT_CONNECTED, RECT},
        Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        },
        System::{
            SystemInformation::GetTickCount64,
            Threading::{
                OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
        UI::{
            Input::{
                KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
                XboxController::{XInputGetState, XINPUT_STATE},
            },
            Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN},
            WindowsAndMessaging::{GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId},
        },
    };
    fn process_image(hwnd: windows_sys::Win32::Foundation::HWND) -> Option<String> {
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == 0 {
                return None;
            }
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return None;
            }
            let mut buffer = [0u16; 32768];
            let mut len = buffer.len() as u32;
            let result = QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut len);
            CloseHandle(handle);
            (result != 0).then(|| String::from_utf16_lossy(&buffer[..len as usize]))
        }
    }
    fn session_media(process: &str) -> Media {
        // Enumerate all sessions rather than the system-wide 'current' session.
        let Some(manager) = Manager::RequestAsync().ok().and_then(|op| op.get().ok()) else {
            return Media::Unknown;
        };
        let Some(sessions) = manager.GetSessions().ok() else {
            return Media::Unknown;
        };
        let exe = process
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(process)
            .to_ascii_lowercase();
        let mut outcome = Media::Unknown;
        for index in 0..sessions.Size().unwrap_or(0) {
            let Some(session) = sessions.GetAt(index).ok() else {
                continue;
            };
            let Some(source) = session
                .SourceAppUserModelId()
                .ok()
                .map(|s| s.to_string().to_ascii_lowercase())
            else {
                continue;
            };
            // Desktop players often report an executable path; packaged apps can report AUMID.
            if !source.contains(&exe) && !source.contains(exe.trim_end_matches(".exe")) {
                continue;
            }
            if let Some(status) = session
                .GetPlaybackInfo()
                .ok()
                .and_then(|p| p.PlaybackStatus().ok())
            {
                if status == Status::Playing {
                    return Media::Playing;
                }
                outcome = Media::Paused;
            }
        }
        outcome
    }
    fn rect(r: RECT) -> Rect {
        Rect {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
    #[derive(Default)]
    pub struct Windows {
        media_cache: Option<(String, Instant, Media)>,
    }
    impl Sensors for Windows {
        fn input_ticks(&mut self) -> Option<(u64, u32)> {
            let mut last = LASTINPUTINFO {
                cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
                dwTime: 0,
            };
            // SAFETY: valid initialized output buffer, no pointer retained by the OS.
            (unsafe { GetLastInputInfo(&mut last) } != 0)
                .then(|| (unsafe { GetTickCount64() }, last.dwTime))
        }
        fn packets(&mut self) -> Result<[Option<u32>; 4], ()> {
            let mut out = [None; 4];
            for (port, slot) in out.iter_mut().enumerate() {
                // SAFETY: XInput writes one XINPUT_STATE to a valid local buffer.
                let mut state: XINPUT_STATE = unsafe { std::mem::zeroed() };
                let code = unsafe { XInputGetState(port as u32, &mut state) };
                if code == 0 {
                    *slot = Some(state.dwPacketNumber);
                } else if code != ERROR_DEVICE_NOT_CONNECTED {
                    return Err(());
                }
            }
            Ok(out)
        }
        fn focus(&mut self) -> Focus {
            // SAFETY: handles and structs are valid and checked before use.
            unsafe {
                let hwnd = GetForegroundWindow();
                if hwnd.is_null() {
                    return Focus::None;
                }
                let mut bounds: RECT = std::mem::zeroed();
                if GetWindowRect(hwnd, &mut bounds) == 0 {
                    return Focus::None;
                }
                let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                if monitor.is_null() {
                    return Focus::None;
                }
                let mut info: MONITORINFO = std::mem::zeroed();
                info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                if GetMonitorInfoW(monitor, &mut info) == 0 {
                    return Focus::None;
                }
                let mut query = 0;
                let exclusive = SHQueryUserNotificationState(&mut query) >= 0
                    && query == QUNS_RUNNING_D3D_FULL_SCREEN;
                let process = process_image(hwnd);
                let media = if let Some(ref path) = process {
                    match &self.media_cache {
                        Some((cached, time, value))
                            if cached == path && time.elapsed() < Duration::from_secs(2) =>
                        {
                            *value
                        }
                        _ => {
                            let value = session_media(path);
                            self.media_cache = Some((path.clone(), Instant::now(), value));
                            value
                        }
                    }
                } else {
                    Media::Unknown
                };
                Focus::Window {
                    rect: rect(bounds),
                    monitor: rect(info.rcMonitor),
                    exclusive,
                    media,
                    process,
                }
            }
        }
    }
    pub fn millis() -> u64 {
        unsafe { GetTickCount64() }
    }
}
#[cfg(not(windows))]
mod platform {
    use super::*;
    #[derive(Default)]
    pub struct Windows;
    impl Sensors for Windows {
        fn input_ticks(&mut self) -> Option<(u64, u32)> {
            None
        }
        fn packets(&mut self) -> Result<[Option<u32>; 4], ()> {
            Err(())
        }
        fn focus(&mut self) -> Focus {
            Focus::None
        }
    }
    pub fn millis() -> u64 {
        0
    }
}

struct Activity {
    sensors: platform::Windows,
    observer: Observer,
    last_sample: Option<Instant>,
    last_publish: Option<Instant>,
    last: Option<Snapshot>,
}
impl Default for Activity {
    fn default() -> Self {
        Self {
            sensors: platform::Windows::default(),
            observer: Observer::default(),
            last_sample: None,
            last_publish: None,
            last: None,
        }
    }
}
impl Activity {
    fn publish(&mut self, sdk: &mut Client) -> Result<(), String> {
        if !sdk.plugin_states_capable() {
            return Ok(());
        }
        let now = Instant::now();
        if self
            .last_sample
            .is_some_and(|t| t.elapsed() < Duration::from_secs(1))
        {
            return Ok(());
        }
        self.last_sample = Some(now);
        let snapshot = self.observer.sample(&mut self.sensors, platform::millis());
        let heartbeat = self
            .last_publish
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(5));
        let stamp = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        for (key, current, previous) in [
            (
                "input.idle_seconds",
                snapshot.idle,
                self.last.and_then(|s| s.idle),
            ),
            (
                "gamepad.recent_seconds",
                snapshot.gamepad,
                self.last.and_then(|s| s.gamepad),
            ),
        ] {
            if heartbeat || current != previous {
                sdk.plugin_state(key, "", current.map(PluginStateValue::Number), &stamp)?;
            }
        }
        for (key, current, previous) in [
            (
                "game.fullscreen",
                snapshot.game,
                self.last.and_then(|s| s.game),
            ),
            (
                "video.fullscreen_playing",
                snapshot.video,
                self.last.and_then(|s| s.video),
            ),
        ] {
            if heartbeat || current != previous {
                sdk.plugin_state(key, "", current.map(PluginStateValue::Bool), &stamp)?;
            }
        }
        self.last = Some(snapshot);
        if heartbeat {
            self.last_publish = Some(now);
        }
        Ok(())
    }
}
impl Plugin for Activity {
    fn event(&mut self, event: Event, sdk: &mut Client) -> Result<(), String> {
        if event.name == "didReceiveGlobalSettings" {
            let settings = event.settings();
            let defaults = ClassificationSettings::default();
            let read_list = |key: &str, fallback: Vec<String>| -> Vec<String> {
                settings[key]
                    .as_array()
                    .and_then(|items| {
                        (items.len() <= 128)
                            .then(|| {
                                items
                                    .iter()
                                    .map(|item| {
                                        item.as_str()
                                            .filter(|s| {
                                                !s.is_empty()
                                                    && s.len() <= 128
                                                    && !s.contains(['\\', '/'])
                                            })
                                            .map(str::to_ascii_lowercase)
                                    })
                                    .collect::<Option<Vec<_>>>()
                            })
                            .flatten()
                    })
                    .unwrap_or(fallback)
            };
            self.observer.set_settings(ClassificationSettings {
                non_games: read_list("nonGames", defaults.non_games),
                games: read_list("games", defaults.games),
            });
            self.last_sample = None;
            self.last = None;
        }
        if event.name == "novydeckCapabilities" {
            self.observer.reset();
            self.last_sample = None;
            self.last_publish = None;
            self.last = None;
            self.publish(sdk)?;
        }
        if event.name == "keyDown" {
            self.last_sample = None;
            self.last_publish = None;
            self.publish(sdk)?;
            sdk.ok(&event.context)?;
        }
        Ok(())
    }
    fn tick(&mut self, sdk: &mut Client) -> Result<(), String> {
        self.publish(sdk)
    }
}
fn main() {
    if let Err(err) = novydeck_sdk::run(Activity::default()) {
        eprintln!("pcactivity: {err}");
        std::process::exit(1);
    }
}
