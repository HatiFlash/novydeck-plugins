use std::{collections::HashMap, time::{Duration, Instant}};
use novydeck_sdk::{face, faces::{self, glyphs}, tr, Client, Event, Plugin};
use serde_json::{json, Value};

const COUNTER: &str = "com.novydeck.counter.counter";
const NOTE: &str = "com.novydeck.counter.note";
const LONG_PRESS: Duration = Duration::from_millis(600);
fn int(settings: &Value, key: &str, fallback: i64) -> i64 { settings[key].as_i64().unwrap_or(fallback) }
/// Seul le début d'un long texte est visible : inutile de mesurer le reste.
fn start(text: &str) -> String { text.chars().take(160).collect() }
fn next_value(settings: &Value, long: bool) -> i64 {
    if long { int(settings, "reset", 0) }
    else { int(settings, "value", 0).saturating_add(int(settings, "step", 1)) }
}
/// Le nombre roule en 0,6 s ; la coche d'une copie reste un peu plus longtemps.
const ROLL: Duration = Duration::from_millis(600);
const CHECK: Duration = Duration::from_millis(1000);
struct State { action: String, settings: Value, pressed: Option<Instant>, before: i64, moved: Option<Instant>, result: Option<(Instant, bool)>, dirty: bool }
impl State {
    fn new(action: String, settings: Value) -> Self {
        let before = int(&settings, "value", 0);
        Self { action, settings, pressed: None, before, moved: None, result: None, dirty: true }
    }
    fn draw(&self) -> face::Face {
        if self.action == COUNTER {
            let t = self.moved.map_or(1.0, |at| at.elapsed().as_secs_f32() / ROLL.as_secs_f32());
            return faces::count(self.before, int(&self.settings, "value", 0), tr("Compteur", "Count"), t);
        }
        let press = self.result.map(|(at, ok)| ((at.elapsed().as_secs_f32() / CHECK.as_secs_f32()).min(1.0), ok));
        let (glyph, text) = if self.action == NOTE { (glyphs::NOTES, "text") } else { (glyphs::COPY, "saved") };
        faces::note(glyph, &start(self.settings[text].as_str().unwrap_or("")), tr("Vide", "Empty"), press)
    }
    /// Une animation est en cours.
    fn moving(&self) -> bool { self.moved.is_some() || self.result.is_some() }
    fn settle(&mut self) {
        if self.moved.is_some_and(|at| at.elapsed() >= ROLL) { self.moved = None; self.before = int(&self.settings, "value", 0); self.dirty = true; }
        if self.result.is_some_and(|(at, _)| at.elapsed() >= CHECK) { self.result = None; self.dirty = true; }
    }
}
#[derive(Default)] struct Counter { states: HashMap<String,State> }
impl Counter {
    fn activate(&mut self, ctx: &str, long: bool, sdk: &mut Client) -> Result<(),String> {
        let Some(state) = self.states.get_mut(ctx) else { return Ok(()); };
        state.dirty = true;
        if state.action == COUNTER {
            state.before = int(&state.settings, "value", 0);
            state.settings["value"] = json!(next_value(&state.settings, long));
            if face::motion() { state.moved = Some(Instant::now()); }
            return sdk.settings(ctx, state.settings.clone());
        }
        let result = if state.action == NOTE {
            // Un appui long sur une note ne fait rien.
            if long { return Ok(()); }
            arboard::Clipboard::new().and_then(|mut clip| clip.set_text(state.settings["text"].as_str().unwrap_or("").to_owned())).map(|()| None)
        } else {
            arboard::Clipboard::new().and_then(|mut clip| {
                if long { clip.get_text().map(Some) }
                else { clip.set_text(state.settings["saved"].as_str().unwrap_or("").to_owned()).map(|()| None) }
            })
        };
        let ok = match result {
            Ok(saved) => { if let Some(saved) = saved { state.settings["saved"] = json!(saved); sdk.settings(ctx,state.settings.clone())?; } true }
            Err(e) => { sdk.log(&format!("Clipboard: {e}"))?; false }
        };
        if sdk.own_effects() { state.result = Some((Instant::now(), ok)); }
        sdk.result(ctx, ok)
    }
}
impl Plugin for Counter {
    fn event(&mut self, event: Event, sdk: &mut Client) -> Result<(),String> {
        let ctx = event.context.clone();
        match event.name.as_str() {
            "willAppear" => { self.states.insert(ctx.clone(), State::new(event.action.clone(),event.settings().clone())); }
            "willDisappear" => { self.states.remove(&ctx); }
            "didReceiveSettings" => { if let Some(state) = self.states.get_mut(&ctx) {
                // L'écho de notre propre enregistrement ne coupe pas l'animation.
                if state.settings != *event.settings() { *state = State { pressed: state.pressed, ..State::new(state.action.clone(), event.settings().clone()) }; }
            } }
            "keyDown" => { if let Some(state) = self.states.get_mut(&ctx) { state.pressed = Some(Instant::now()); } }
            "keyUp" => { if let Some(state) = self.states.get_mut(&ctx) {
                let held = state.pressed.take().map(|t|t.elapsed()).unwrap_or_default();
                self.activate(&ctx, held >= LONG_PRESS,sdk)?;
            } }
            _ => {}
        }
        Ok(())
    }
    fn tick(&mut self, _sdk: &mut Client) -> Result<(),String> { Ok(()) }
    fn frame(&mut self, sdk: &mut Client) -> Result<bool,String> {
        let mut playing = false;
        for (ctx, state) in &mut self.states {
            state.settle();
            if state.moving() || std::mem::take(&mut state.dirty) { sdk.image(ctx, &state.draw().png()?)?; }
            playing |= state.moving();
        }
        Ok(playing)
    }
}
fn main() { if let Err(e) = novydeck_sdk::run(Counter::default()) { eprintln!("counter: {e}"); std::process::exit(1); } }
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn settings_defaults() { assert_eq!(int(&Value::Null,"step",1),1); assert_eq!(int(&json!({"step":3}),"step",1),3); }
    #[test] fn long_press_boundary() { assert!(Duration::from_millis(600) >= LONG_PRESS); assert!(Duration::from_millis(599) < LONG_PRESS); }
    #[test] fn safe_short_utf8() { assert_eq!(start("é"),"é"); assert_eq!(start(&"é".repeat(500)).chars().count(),160); }
    #[test] fn step_and_reset() { let s=json!({"value":4,"step":3,"reset":1}); assert_eq!(next_value(&s,false),7); assert_eq!(next_value(&s,true),1); }
}
