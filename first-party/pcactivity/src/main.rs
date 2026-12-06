use novydeck_pcactivity::{Focus, Observer, Sensors, Snapshot};
use novydeck_sdk::{Client, Event, Plugin, PluginStateValue};
use std::time::{Duration, Instant};

#[cfg(windows)]
mod platform {
    use super::*;
    use novydeck_pcactivity::{Media, Rect};
    use windows_sys::Win32::{
        Foundation::{ERROR_DEVICE_NOT_CONNECTED, RECT},
        Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        },
        System::SystemInformation::GetTickCount64,
        UI::{
            Input::{
                KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
                XboxController::{XInputGetState, XINPUT_STATE},
            },
            Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN},
            WindowsAndMessaging::{GetForegroundWindow, GetWindowRect},
        },
    };
    fn rect(r: RECT) -> Rect {
        Rect {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
    pub struct Windows;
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
                // This notification is system-wide; without process attribution it is NOT
                // evidence that this foreground window owns the D3D exclusive session.
                let _ = exclusive;
                Focus::Window {
                    rect: rect(bounds),
                    monitor: rect(info.rcMonitor),
                    exclusive: false,
                    media: Media::Unknown,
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
            sensors: platform::Windows,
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
