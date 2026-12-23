use chrono::{Local, Timelike};
use novydeck_sdk::{face, faces, tr, Client, Event, Plugin};
use serde_json::Value;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

const CLOCK: &str = "com.novydeck.clock.clock";
const TIMER: &str = "com.novydeck.clock.timer";
const LONG_PRESS: Duration = Duration::from_millis(600);
const ALARM: Duration = Duration::from_secs(6);
/// Images nécessaires pour qu'une aiguille se pose sur sa seconde.
const STEPS: u32 = 5;

fn duration_text(secs: u64) -> String {
    if secs >= 3600 {
        return format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60);
    }
    format!("{:02}:{:02}", secs / 60, secs % 60)
}
fn duration_from_settings(settings: &Value) -> u64 {
    settings["seconds"].as_u64().unwrap_or(300).clamp(1, 86400)
}
/// Instant dessiné : tant qu'il ne change pas, aucune image ne part.
type Drawn = (u64, u32, bool, u32);

struct State {
    action: String,
    settings: Value,
    pressed: Option<Instant>,
    running_since: Option<Instant>,
    elapsed: Duration,
    alarm: Option<Instant>,
    /// Dernier appui, pour l'animation lecture/pause.
    popped: Option<Instant>,
    visible: bool,
    drawn: Option<Drawn>,
}
impl State {
    fn new(action: String, settings: Value) -> Self {
        Self {
            action,
            settings,
            pressed: None,
            running_since: None,
            elapsed: Duration::ZERO,
            alarm: None,
            popped: None,
            visible: true,
            drawn: None,
        }
    }
    fn elapsed(&self) -> Duration {
        self.elapsed
            + self
                .running_since
                .map(|start| start.elapsed())
                .unwrap_or_default()
    }
    fn reset(&mut self) {
        self.elapsed = Duration::ZERO;
        self.running_since = None;
        self.alarm = None;
    }
    /// Rien à conserver quand la touche quitte l'écran.
    fn idle(&self) -> bool {
        self.running_since.is_none() && self.elapsed.is_zero() && self.alarm.is_none()
    }
    fn press(&mut self, held: Duration) {
        self.popped = Some(Instant::now());
        // Un appui fait d'abord taire la sonnerie.
        if held >= LONG_PRESS || self.alarm.is_some() {
            self.reset();
            return;
        }
        if let Some(since) = self.running_since.take() {
            self.elapsed += since.elapsed();
        } else if self.action != CLOCK {
            self.running_since = Some(Instant::now());
        }
    }
    /// Le minuteur vient de finir.
    fn rings(&mut self) -> bool {
        let over = self.action == TIMER
            && self.running_since.is_some()
            && self.elapsed().as_secs() >= duration_from_settings(&self.settings);
        if over {
            self.reset();
            self.alarm = Some(Instant::now());
        }
        if self.alarm.is_some_and(|since| since.elapsed() >= ALARM) {
            self.alarm = None;
        }
        over
    }
    /// Prochaine image, si elle diffère de la précédente.
    fn next(&mut self, motion: bool) -> Option<face::Face> {
        let step = |ms: u32| if motion { (ms / 50).min(STEPS) } else { STEPS };
        let pop = match self.popped.map(|at| at.elapsed().as_secs_f32() / 0.4) {
            Some(t) if t < 1.0 && motion => t,
            _ => {
                self.popped = None;
                1.0
            }
        };
        let playing = (pop * 8.0) as u32;
        if let Some(since) = self.alarm {
            let t = since.elapsed().as_secs_f32();
            let frame = if motion { (t * 20.0) as u32 } else { 0 };
            return self.draws((u64::MAX, frame, true, 0)).then(|| {
                faces::alarm(
                    tr("C'est fini !", "Time's up!"),
                    if motion { t } else { 0.0 },
                )
            });
        }
        if self.action == CLOCK {
            let now = Local::now();
            let ms = now.timestamp_subsec_millis();
            if !self.draws((now.timestamp() as u64, step(ms), true, 0)) {
                return None;
            }
            let half = self.settings["format12"].as_bool().unwrap_or(false);
            let time = now.format(if half { "%I:%M" } else { "%H:%M" }).to_string();
            let small = if self.settings["showDate"].as_bool().unwrap_or(false) {
                now.format("%d/%m/%Y")
            } else if half {
                now.format("%p")
            } else {
                now.format("%S")
            };
            let ring = faces::beat(now.second(), if motion { ms } else { 999 });
            return Some(faces::clock(&time, &small.to_string(), ring));
        }
        let running = self.running_since.is_some();
        let elapsed = self.elapsed();
        let (secs, ms) = (elapsed.as_secs(), elapsed.subsec_millis());
        let settled = if running { step(ms) } else { STEPS };
        if !self.draws((secs, settled, running, playing)) {
            return None;
        }
        let shown_ms = if running && motion { ms } else { 999 };
        Some(if self.action == TIMER {
            let length = duration_from_settings(&self.settings);
            let left = length.saturating_sub(secs);
            let passed = secs as f32 - 1.0 + (faces::beat(1, shown_ms) * 60.0).clamp(0.0, 1.0);
            let ring = 1.0 - passed.max(0.0) / length as f32;
            faces::duration(&duration_text(left), ring, running, true, pop)
        } else {
            let ring = faces::beat((secs % 60) as u32, shown_ms);
            faces::duration(&duration_text(secs), ring, running, false, pop)
        })
    }
    fn draws(&mut self, now: Drawn) -> bool {
        self.drawn.replace(now) != Some(now)
    }
}
#[derive(Default)]
struct Clock {
    states: HashMap<String, State>,
}
impl Plugin for Clock {
    fn event(&mut self, event: Event, _sdk: &mut Client) -> Result<(), String> {
        let ctx = event.context.clone();
        match event.name.as_str() {
            "willAppear" => {
                // Un minuteur lancé continue pendant qu'une autre page est affichée.
                let kept = self.states.remove(&ctx).filter(|state| {
                    state.action == event.action
                        && duration_from_settings(&state.settings)
                            == duration_from_settings(event.settings())
                });
                let mut state = kept
                    .unwrap_or_else(|| State::new(event.action.clone(), event.settings().clone()));
                state.settings = event.settings().clone();
                state.visible = true;
                state.drawn = None;
                self.states.insert(ctx, state);
            }
            "willDisappear" => {
                if let Some(state) = self.states.get_mut(&ctx) {
                    state.visible = false;
                    state.pressed = None;
                }
                self.states
                    .retain(|_, state| state.visible || !state.idle());
            }
            "didReceiveSettings" => {
                if let Some(state) = self.states.get_mut(&ctx) {
                    if duration_from_settings(&state.settings)
                        != duration_from_settings(event.settings())
                    {
                        state.reset();
                    }
                    state.settings = event.settings().clone();
                    state.drawn = None;
                }
            }
            "keyDown" => {
                if let Some(state) = self.states.get_mut(&ctx) {
                    state.pressed = Some(Instant::now());
                }
            }
            "keyUp" => {
                if let Some(state) = self.states.get_mut(&ctx) {
                    let held = state.pressed.take().map(|t| t.elapsed());
                    state.press(held.unwrap_or_default());
                    state.drawn = None;
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn tick(&mut self, sdk: &mut Client) -> Result<(), String> {
        for (ctx, state) in &mut self.states {
            if state.rings() {
                sdk.result(ctx, false)?;
            }
        }
        self.states
            .retain(|_, state| state.visible || !state.idle());
        Ok(())
    }
    fn frame(&mut self, sdk: &mut Client) -> Result<bool, String> {
        let motion = face::motion();
        let mut live = false;
        for (ctx, state) in self.states.iter_mut().filter(|(_, state)| state.visible) {
            if let Some(face) = state.next(motion) {
                sdk.image(ctx, &face.png()?)?;
            }
            live |= state.action == CLOCK
                || state.running_since.is_some()
                || state.alarm.is_some()
                || state.popped.is_some();
        }
        Ok(live)
    }
}
fn main() {
    if let Err(e) = novydeck_sdk::run(Clock::default()) {
        eprintln!("clock: {e}");
        std::process::exit(1);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timer_format() {
        assert_eq!(duration_text(125), "02:05");
        assert_eq!(duration_from_settings(&serde_json::json!({"seconds":0})), 1);
    }
    #[test]
    fn long_press_resets() {
        let mut s = State::new(TIMER.into(), Value::Null);
        s.press(Duration::ZERO);
        assert!(s.running_since.is_some());
        s.press(Duration::from_millis(600));
        assert!(s.running_since.is_none());
        assert_eq!(s.elapsed(), Duration::ZERO);
    }
    #[test]
    fn long_durations_show_hours() {
        assert_eq!(duration_text(3725), "1:02:05");
        assert_eq!(duration_text(3599), "59:59");
    }
    #[test]
    fn a_still_key_sends_nothing() {
        let mut s = State::new(TIMER.into(), Value::Null);
        assert!(s.next(false).is_some());
        assert!(s.next(false).is_none());
        s.press(Duration::ZERO);
        assert!(s.next(false).is_some(), "le départ se voit");
    }
    #[test]
    fn a_press_silences_the_alarm_before_anything_else() {
        let mut s = State::new(TIMER.into(), serde_json::json!({"seconds":1}));
        s.running_since = Instant::now().checked_sub(Duration::from_secs(2));
        assert!(s.rings() && s.alarm.is_some() && !s.idle());
        assert!(!s.rings(), "une seule alerte");
        s.press(Duration::ZERO);
        assert!(s.alarm.is_none() && s.running_since.is_none() && s.idle());
    }
}
