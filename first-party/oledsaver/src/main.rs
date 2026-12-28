mod overlay;
use novydeck_sdk::{face, faces, ActionRequest, ActionSource, Client, Event, Plugin};
use overlay::{window, Look, Style};
use serde_json::{json, Value};
use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, RECT},
    Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW},
    UI::WindowsAndMessaging::*,
};

/// L'écran s'éteint et la lune se lève ; au retour, tout va plus vite.
const NIGHTFALL: f32 = 1.3;
const SUNRISE: f32 = 0.8;
/// Images par seconde de la nuit : assez pour des étoiles qui scintillent.
const NIGHT_RATE: f32 = 8.0;
/// Ce que montre une touche : jour ou nuit, et depuis quand.
struct Night {
    covered: bool,
    since: Option<Instant>,
    drawn: Option<usize>,
}
impl Night {
    fn new(covered: bool) -> Self {
        Self {
            covered,
            since: None,
            drawn: None,
        }
    }
    fn set(&mut self, covered: bool) {
        if covered != self.covered {
            *self = Self {
                covered,
                since: Some(Instant::now()),
                drawn: None,
            };
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct Screen {
    name: String,
    rect: Rect,
    primary: bool,
}
unsafe extern "system" fn enumerate(m: HMONITOR, _dc: HDC, _rect: *mut RECT, data: LPARAM) -> i32 {
    let screens = &mut *(data as *mut Vec<Screen>);
    let mut info: MONITORINFOEXW = zeroed();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if GetMonitorInfoW(m, &mut info.monitorInfo) != 0 {
        let name = String::from_utf16_lossy(
            &info.szDevice[..info
                .szDevice
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(info.szDevice.len())],
        );
        let r = info.monitorInfo.rcMonitor;
        let primary = (info.monitorInfo.dwFlags & 1) != 0;
        screens.push(Screen {
            name,
            rect: Rect {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
            },
            primary,
        });
    }
    1
}
fn monitors() -> Vec<Screen> {
    let mut screens = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(enumerate),
            &mut screens as *mut _ as isize,
        );
    }
    screens
}
/// Screen recorded when the user ticked it in the inspector (robust identity: name, rectangle, index).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Wanted {
    name: String,
    index: usize,
    rect: Rect,
}
#[derive(Debug, Clone, PartialEq, Eq)]
enum Target {
    All,
    Others,
    Primary,
    Index(usize),
    List(Vec<Wanted>),
}
fn wanted(v: &Value) -> Option<Wanted> {
    let n = |k: &str| v[k].as_i64().and_then(|x| i32::try_from(x).ok());
    let (x, y, w, h) = (n("x")?, n("y")?, n("w")?, n("h")?);
    Some(Wanted {
        name: v["name"].as_str()?.to_string(),
        index: usize::try_from(v["index"].as_u64()?).ok()?,
        rect: Rect {
            left: x,
            top: y,
            right: x.checked_add(w)?,
            bottom: y.checked_add(h)?,
        },
    })
}
fn target(settings: &Value) -> Target {
    if let Some(list) = settings["monitors"].as_array() {
        if !list.is_empty() {
            return Target::List(list.iter().filter_map(wanted).collect());
        }
    }
    match settings["monitor"].as_str() {
        Some("all") => return Target::All,
        Some("others") => return Target::Others,
        Some("primary") => return Target::Primary,
        _ => {}
    }
    Target::Index(usize::try_from(settings["monitor"].as_u64().unwrap_or(0)).unwrap_or(usize::MAX))
}
fn move_close(settings: &Value) -> bool {
    settings["closeOnMove"].as_bool().unwrap_or(false)
}
fn keep_focus(settings: &Value) -> bool {
    settings["keepFocus"].as_bool().unwrap_or(false)
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    On,
    Off,
    Toggle,
}
fn mode_checked(settings: &Value) -> Result<Mode, String> {
    match settings["mode"].as_str() {
        None | Some("toggle") => Ok(Mode::Toggle),
        Some("on") => Ok(Mode::On),
        Some("off") => Ok(Mode::Off),
        _ => Err("Invalid OLED mode".into()),
    }
}
#[cfg(test)]
fn mode(settings: &Value) -> Mode {
    mode_checked(settings).unwrap_or(Mode::Toggle)
}
/// What opened an overlay: lets OFF find it again even if names, rectangles or numbering changed.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Origin {
    All,
    Others,
    Primary,
    Index(usize),
    Key(String, Rect),
}
/// Overlay currently open: screen name, origin of the request, rectangle.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
struct ActiveInfo {
    name: String,
    origin: Origin,
    rect: Rect,
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct Open {
    origin: Origin,
    screen: Screen,
}
#[derive(Debug, Default, PartialEq, Eq)]
struct Plan {
    open: Vec<Open>,
    close: Vec<String>,
    relinquish: Vec<String>,
    alert: bool,
}
/// Legacy has no ownership semantics; source-aware actions use the explicit auto-owned screen set.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Manual,
    Auto,
    Unknown,
}
/// Pure: resolve each saved screen by name+rectangle, exact rectangle (position first: Windows may renumber names), name, then index; one screen per entry.
fn resolve(list: &[Wanted], screens: &[Screen]) -> Vec<Option<usize>> {
    let mut out = vec![None; list.len()];
    let mut used = vec![false; screens.len()];
    let rules: [fn(&Wanted, usize, &Screen) -> bool; 4] = [
        |w, _, s| w.name == s.name && w.rect == s.rect,
        |w, _, s| w.rect == s.rect,
        |w, _, s| w.name == s.name,
        |w, i, _| w.index == i,
    ];
    for rule in rules {
        for (j, w) in list.iter().enumerate() {
            if out[j].is_some() {
                continue;
            }
            if let Some(i) = screens
                .iter()
                .enumerate()
                .position(|(i, s)| !used[i] && rule(w, i, s))
            {
                out[j] = Some(i);
                used[i] = true;
            }
        }
    }
    out
}
/// Current screens designated by the setting, with the origin to record on their overlay.
fn targets<'a>(target: &Target, screens: &'a [Screen]) -> Vec<(&'a Screen, Origin)> {
    match target{
    Target::All=>screens.iter().map(|s|(s,Origin::All)).collect(),
    Target::Others=>screens.iter().filter(|s|!s.primary).map(|s|(s,Origin::Others)).collect(),
    Target::Primary=>screens.iter().filter(|s|s.primary).map(|s|(s,Origin::Primary)).collect(),
    Target::Index(i)=>screens.get(*i).map(|s|(s,Origin::Index(*i))).into_iter().collect(),
    Target::List(list)=>resolve(list,screens).into_iter().zip(list).filter_map(|(r,w)|r.map(|i|{
        let screen=&screens[i];
        if screen.name!=w.name&&screen.rect==w.rect{
            eprintln!("oledsaver: display renumbering detected: saved {} now matches position {:?} of {}; using the rectangle",w.name,w.rect,screen.name);
        }else if screen.name==w.name&&screen.rect!=w.rect{
            eprintln!("oledsaver: saved rectangle for {} is stale ({:?}); no screen has it, using current rectangle {:?} for {}",w.name,w.rect,screen.rect,screen.name);
        }
        (screen,Origin::Key(w.name.clone(),w.rect))
    })).collect()
}
}
/// Active overlays this key controls (see Origin): by resolved screen name or by the origin that opened them.
fn matching(target: &Target, screens: &[Screen], active: &[ActiveInfo]) -> Vec<String> {
    let tg = targets(target, screens);
    active
        .iter()
        .filter(|a| match target {
            Target::All => true,
            Target::Others => {
                a.origin == Origin::Others || screens.iter().any(|s| s.name == a.name && !s.primary)
            }
            Target::Primary => {
                a.origin == Origin::Primary || screens.iter().any(|s| s.name == a.name && s.primary)
            }
            Target::Index(i) => {
                a.origin == Origin::Index(*i) || tg.iter().any(|(s, _)| s.name == a.name)
            }
            Target::List(list) => {
                tg.iter().any(|(s, _)| s.name == a.name)
                    || list
                        .iter()
                        .any(|w| a.origin == Origin::Key(w.name.clone(), w.rect))
            }
        })
        .map(|a| a.name.clone())
        .collect()
}
fn plan(settings: &Value, screens: &[Screen], active: &[ActiveInfo]) -> Result<Plan, String> {
    let mode = mode_checked(settings)?;
    let target = target(settings);
    let found = matching(&target, screens, active);
    let tg = targets(&target, screens);
    let mut plan = Plan::default();
    if mode == Mode::Off || (mode == Mode::Toggle && !found.is_empty()) {
        plan.close = found;
    } else {
        for (screen, origin) in &tg {
            if !active.iter().any(|a| a.name == screen.name)
                && !plan.open.iter().any(|o| o.screen.name == screen.name)
            {
                plan.open.push(Open {
                    origin: origin.clone(),
                    screen: (*screen).clone(),
                });
            }
        }
    }
    plan.alert = plan.open.is_empty() && plan.close.is_empty() && tg.is_empty();
    Ok(plan)
}
/// Source-aware planning is pure; the legacy keyUp path keeps calling `plan` unchanged.
/// `owned` must contain only screens whose creation was confirmed for this plugin session.
fn plan_for(
    settings: &Value,
    screens: &[Screen],
    active: &[ActiveInfo],
    owned: &[String],
    source: Source,
) -> Result<Plan, String> {
    let mode = mode_checked(settings)?;
    let designated = target(settings);
    let found = matching(&designated, screens, active);
    let mut result = plan(settings, screens, active)?;
    match source {
        Source::Manual => {
            // An explicit gesture takes priority even when an ON keeps the window open.
            result.relinquish = found
                .into_iter()
                .filter(|name| owned.contains(name))
                .collect();
        }
        Source::Auto | Source::Unknown => {
            if source == Source::Unknown
                || mode == Mode::Off
                || (mode == Mode::Toggle && !found.is_empty())
            {
                result.open.clear();
                result.close = found
                    .into_iter()
                    .filter(|name| owned.contains(name))
                    .collect();
                result.relinquish = result.close.clone();
                // No owned screen is a successful no-op, not a missing-screen alert.
                if targets(&designated, screens).is_empty() && result.close.is_empty() {
                    result.alert = source != Source::Unknown;
                } else {
                    result.alert = false;
                }
            }
        }
    }
    Ok(result)
}
/// On partial creation failure, only windows actually created by this plan may be rolled back.
fn rollback_created(plan: &Plan, created: &[String]) -> Vec<String> {
    plan.open
        .iter()
        .filter(|open| created.contains(&open.screen.name))
        .map(|open| open.screen.name.clone())
        .collect()
}
const MAX_OWNED_SCREENS: usize = 32;
trait Backend {
    type Handle;
    fn screens(&mut self) -> Vec<Screen>;
    fn open(&mut self, screen: Screen, style: Style) -> Result<Self::Handle, &'static str>;
    fn close(
        &mut self,
        name: &str,
        handle: Self::Handle,
    ) -> Result<(), (Self::Handle, &'static str)>;
    fn is_finished(&self, handle: &Self::Handle) -> bool;
}
trait Sink {
    fn action_ack_capable(&self) -> bool;
    fn announce_action_ack(&mut self) -> Result<(), String>;
    fn send_ack(&mut self, message: Value) -> Result<(), String>;
    fn inspector(&mut self, ctx: &str, payload: Value) -> Result<(), String>;
    fn alert(&mut self, ctx: &str) -> Result<(), String>;
}
impl Sink for Client {
    fn action_ack_capable(&self) -> bool {
        self.action_ack_capable()
    }
    fn announce_action_ack(&mut self) -> Result<(), String> {
        self.announce_action_ack()
    }
    fn send_ack(&mut self, message: Value) -> Result<(), String> {
        self.send(message)
    }
    fn inspector(&mut self, ctx: &str, payload: Value) -> Result<(), String> {
        self.inspector(ctx, payload)
    }
    fn alert(&mut self, ctx: &str) -> Result<(), String> {
        self.alert(ctx)
    }
}
struct Win32Handle {
    hwnd: isize,
    join: thread::JoinHandle<()>,
    closing: Arc<AtomicBool>,
}
#[derive(Default)]
struct Win32Backend;
impl Backend for Win32Backend {
    type Handle = Win32Handle;
    fn screens(&mut self) -> Vec<Screen> {
        monitors()
    }
    fn open(&mut self, screen: Screen, style: Style) -> Result<Self::Handle, &'static str> {
        let (tx, rx) = mpsc::channel();
        let closing = Arc::new(AtomicBool::new(false));
        let seen = closing.clone();
        let join = thread::spawn(move || window(screen, style, seen, tx));
        match rx.recv() {
            Ok(Ok(hwnd)) if hwnd != 0 => Ok(Win32Handle {
                hwnd,
                join,
                closing,
            }),
            Ok(Err(code)) => {
                let _ = join.join();
                Err(code)
            }
            _ => {
                let _ = join.join();
                Err("WINDOW_CREATE_FAILED")
            }
        }
    }
    fn close(
        &mut self,
        _name: &str,
        handle: Self::Handle,
    ) -> Result<(), (Self::Handle, &'static str)> {
        // La fenêtre se retire d'elle-même en un quart de seconde : on ne l'attend pas.
        if !self.is_finished(&handle) {
            let posted = unsafe { PostMessageW(handle.hwnd as HWND, WM_CLOSE, 0, 0) };
            if posted == 0 && !self.is_finished(&handle) {
                return Err((handle, "WINDOW_CLOSE_FAILED"));
            }
        }
        Ok(())
    }
    fn is_finished(&self, handle: &Self::Handle) -> bool {
        handle.closing.load(Ordering::Acquire) || handle.join.is_finished()
    }
}
struct Active<H> {
    info: ActiveInfo,
    handle: H,
}
/// Tracks one physical press per context and a bounded replay window per plugin session.
#[derive(Default)]
struct Presses {
    down: HashMap<String, (String, ActionRequest)>,
    seen: VecDeque<String>,
}
impl Presses {
    fn accept(&mut self, event: &Event, capable: bool) -> Result<Option<ActionRequest>, String> {
        let ctx = &event.context;
        let paired = self.down.remove(ctx);
        let request = event.action_request()?;
        if request
            .as_ref()
            .is_some_and(|r| r.source == ActionSource::Auto)
            && !capable
        {
            return Err("automatic action without capability".into());
        }
        if event.name == "keyDown" {
            if let Some(ref r) = request {
                if self.seen.contains(&r.request_id) {
                    return Err("replayed action".into());
                }
                self.seen.push_back(r.request_id.clone());
                if self.seen.len() > 256 {
                    self.seen.pop_front();
                }
                self.down
                    .insert(ctx.clone(), (event.action.clone(), r.clone()));
            }
            return Ok(None);
        }
        match (request, paired) {
            (None, None) => Ok(None), // Old hosts send no provenance: retain historical manual behavior.
            (Some(up), Some((action, down))) if action == event.action && up == down => {
                Ok(Some(up))
            }
            _ => Err("unpaired action".into()),
        }
    }
}
struct Saver<B: Backend = Win32Backend> {
    contexts: HashMap<String, Value>,
    active: HashMap<String, Active<B::Handle>>,
    owned: BTreeSet<String>,
    presses: Presses,
    backend: B,
    nights: HashMap<String, Night>,
    /// Images de la nuit, dessinées une fois puis rejouées.
    loops: Vec<Option<Vec<u8>>>,
}
impl<B: Backend + Default> Default for Saver<B> {
    fn default() -> Self {
        Self::new(B::default())
    }
}
impl<B: Backend> Saver<B> {
    fn new(backend: B) -> Self {
        Self {
            contexts: HashMap::new(),
            active: HashMap::new(),
            owned: BTreeSet::new(),
            presses: Presses::default(),
            backend,
            nights: HashMap::new(),
            loops: vec![None; (faces::NIGHT_LOOP * NIGHT_RATE) as usize],
        }
    }
    fn infos(&self) -> Vec<ActiveInfo> {
        self.active.values().map(|a| a.info.clone()).collect()
    }
    fn owned_list(&self) -> Vec<String> {
        self.owned.iter().cloned().collect()
    }
    fn close_screen(&mut self, screen: &str) -> Result<(), &'static str> {
        let Some(active) = self.active.remove(screen) else {
            return Ok(());
        };
        let Active { info, handle } = active;
        match self.backend.close(screen, handle) {
            Ok(()) => {
                self.owned.remove(screen);
                Ok(())
            }
            Err((handle, code)) => {
                self.active
                    .insert(screen.to_string(), Active { info, handle });
                Err(code)
            }
        }
    }
    fn prune_closed(&mut self) -> bool {
        let closed = self
            .active
            .iter()
            .filter(|(_, a)| self.backend.is_finished(&a.handle))
            .map(|(k, _)| k.clone())
            .collect::<Vec<_>>();
        let mut changed = false;
        for screen in &closed {
            if self.close_screen(screen).is_ok() {
                changed = true;
            }
        }
        changed
    }
    /// Note l'état mesuré ; `frame` l'anime.
    fn display(&mut self, ctx: &str) {
        let screens = self.backend.screens();
        let covered = self
            .contexts
            .get(ctx)
            .is_some_and(|s| !matching(&target(s), &screens, &self.infos()).is_empty());
        self.nights
            .entry(ctx.to_string())
            .or_insert_with(|| Night::new(covered))
            .set(covered);
    }
    fn refresh(&mut self) {
        let contexts = self.contexts.keys().cloned().collect::<Vec<_>>();
        for ctx in contexts {
            self.display(&ctx);
        }
    }
    /// Images à envoyer maintenant, et s'il y en aura d'autres.
    fn faces(
        &mut self,
        clock: f32,
        motion: bool,
    ) -> Result<(Vec<(String, Vec<u8>)>, bool), String> {
        let mut out = Vec::new();
        let mut playing = false;
        for (ctx, night) in &mut self.nights {
            let over = if night.covered { NIGHTFALL } else { SUNRISE };
            if let Some(since) = night.since.filter(|_| motion) {
                let t = since.elapsed().as_secs_f32() / over;
                if t < 1.0 {
                    playing = true;
                    let p = if night.covered { t } else { 1.0 - t };
                    out.push((ctx.clone(), faces::saver(p, clock).png()?));
                    continue;
                }
            }
            night.since = None;
            if !night.covered {
                if night.drawn.replace(0).is_none() {
                    out.push((ctx.clone(), faces::saver(0.0, 0.0).png()?));
                }
                continue;
            }
            playing |= motion;
            let count = self.loops.len();
            let step = if motion {
                (clock * NIGHT_RATE) as usize % count
            } else {
                0
            };
            if night.drawn.replace(step) == Some(step) {
                continue;
            }
            let png = match &mut self.loops[step] {
                Some(png) => png.clone(),
                empty => empty
                    .insert(faces::saver(1.0, step as f32 / NIGHT_RATE).png()?)
                    .clone(),
            };
            out.push((ctx.clone(), png));
        }
        Ok((out, playing))
    }
    fn list(&mut self, ctx: &str, sink: &mut impl Sink) -> Result<(), String> {
        let screens=self.backend.screens().iter().enumerate().map(|(index,m)|json!({"index":index,"name":m.name,"x":m.rect.left,"y":m.rect.top,"primary":m.primary,"width":m.rect.right-m.rect.left,"height":m.rect.bottom-m.rect.top})).collect::<Vec<_>>();
        sink.inspector(ctx, json!({"monitors":screens}))
    }
    fn emit_ack(
        &self,
        ctx: &str,
        action: &str,
        request: &ActionRequest,
        error: Option<&'static str>,
        sink: &mut impl Sink,
    ) -> Result<(), String> {
        let owned = self.owned_list();
        let msg = novydeck_sdk::action_ack_message(
            ctx,
            action,
            &request.request_id,
            error.is_none(),
            &owned,
            error,
        )?;
        sink.send_ack(msg)
    }
    fn execute_plan(
        &mut self,
        settings: &Value,
        plan: Plan,
        source: Option<Source>,
    ) -> Option<&'static str> {
        let mut error = None;
        let is_auto = matches!(source, Some(Source::Auto | Source::Unknown));
        for name in &plan.close {
            if let Err(code) = self.close_screen(name) {
                error.get_or_insert(code);
            }
        }
        if matches!(source, Some(Source::Manual)) {
            for name in &plan.relinquish {
                self.owned.remove(name);
            }
        }
        let mut created = Vec::new();
        if error.is_none() {
            let style = Style {
                close_on_move: move_close(settings),
                keep_focus: keep_focus(settings),
                look: Look::parse(settings),
            };
            for open in &plan.open {
                if is_auto {
                    if self.owned.len() >= MAX_OWNED_SCREENS {
                        error = Some("TOO_MANY_SCREENS");
                        break;
                    }
                    if open.screen.name.is_empty() || open.screen.name.len() > 128 {
                        error = Some("INVALID_SCREEN_NAME");
                        break;
                    }
                }
                let info = ActiveInfo {
                    name: open.screen.name.clone(),
                    origin: open.origin.clone(),
                    rect: open.screen.rect,
                };
                match self.backend.open(open.screen.clone(), style) {
                    Ok(handle) => {
                        self.active
                            .insert(info.name.clone(), Active { info, handle });
                        if is_auto {
                            self.owned.insert(open.screen.name.clone());
                        }
                        created.push(open.screen.name.clone());
                    }
                    Err(code) => {
                        error = Some(code);
                        break;
                    }
                }
            }
            if error.is_some() {
                for name in rollback_created(&plan, &created) {
                    let _ = self.close_screen(&name);
                }
            }
        }
        if error.is_none() && plan.alert {
            error = Some("NO_TARGET");
        }
        error
    }
    fn handle_event(&mut self, event: Event, sink: &mut impl Sink) -> Result<(), String> {
        let ctx = event.context.clone();
        match event.name.as_str() {
            "willAppear" => {
                self.contexts.insert(ctx.clone(), event.settings().clone());
                self.nights.remove(&ctx);
                self.display(&ctx);
            }
            "didReceiveSettings" => {
                self.contexts.insert(ctx.clone(), event.settings().clone());
                self.display(&ctx);
            }
            "propertyInspectorDidAppear" => {
                self.list(&ctx, sink)?;
            }
            "willDisappear" => {
                self.contexts.remove(&ctx);
                self.nights.remove(&ctx);
                // A macro may remove the opening key before a different key turns this screen off.
                // Keep the overlay alive until explicitly closed or dismissed by input.
            }
            "novydeckCapabilities" => {
                self.presses = Presses::default();
                sink.announce_action_ack()?;
            }
            "keyDown" => {
                let _ = self.presses.accept(&event, sink.action_ack_capable());
            }
            "keyUp" => {
                let request = match self.presses.accept(&event, sink.action_ack_capable()) {
                    Ok(r) => r,
                    Err(_) => return Ok(()),
                };
                self.prune_closed();
                let Some(settings) = self.contexts.get(&ctx).cloned() else {
                    if let Some(request) = request {
                        self.emit_ack(
                            &ctx,
                            &event.action,
                            &request,
                            Some("UNKNOWN_CONTEXT"),
                            sink,
                        )?;
                    }
                    return Ok(());
                };
                let screens = self.backend.screens();
                let source = request.as_ref().map(|r| match r.source {
                    ActionSource::Manual => Source::Manual,
                    ActionSource::Auto => Source::Auto,
                });
                let planned = match source {
                    Some(src) => {
                        plan_for(&settings, &screens, &self.infos(), &self.owned_list(), src)
                    }
                    None => plan(&settings, &screens, &self.infos()),
                };
                let error = match planned {
                    Ok(plan) => {
                        let err = self.execute_plan(&settings, plan, source);
                        if err.is_some() {
                            sink.alert(&ctx)?;
                        }
                        self.refresh();
                        err
                    }
                    Err(_) => {
                        sink.alert(&ctx)?;
                        Some("INVALID_SETTINGS")
                    }
                };
                if let Some(request) = request {
                    self.emit_ack(&ctx, &event.action, &request, error, sink)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn handle_tick(&mut self) {
        if self.prune_closed() {
            self.refresh();
        }
    }
}
impl<B: Backend> Drop for Saver<B> {
    fn drop(&mut self) {
        let screens = self.active.keys().cloned().collect::<Vec<_>>();
        for screen in screens {
            let _ = self.close_screen(&screen);
        }
    }
}
impl Plugin for Saver<Win32Backend> {
    fn event(&mut self, event: Event, sdk: &mut Client) -> Result<(), String> {
        self.handle_event(event, sdk)
    }
    fn tick(&mut self, _sdk: &mut Client) -> Result<(), String> {
        self.handle_tick();
        Ok(())
    }
    fn frame(&mut self, sdk: &mut Client) -> Result<bool, String> {
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        let clock = START.get_or_init(Instant::now).elapsed().as_secs_f32() % faces::NIGHT_LOOP;
        let (images, playing) = self.faces(clock, face::motion())?;
        for (ctx, png) in images {
            sdk.image(&ctx, &png)?;
        }
        Ok(playing)
    }
}
/// Vraies coordonnées des écrans : sans cela, Windows réduit la taille d'un écran agrandi
/// (3840 × 2160 à 150 % devient 2560 × 1440) sans déplacer ses voisins, et le plan est faux.
fn real_pixels() {
    use windows_sys::Win32::UI::HiDpi::{
        SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    // SAFETY: called first in main, before any window or screen query.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}
fn main() {
    real_pixels();
    if let Err(e) = novydeck_sdk::run(Saver::<Win32Backend>::default()) {
        eprintln!("oledsaver: {e}");
        std::process::exit(1)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn screens_are_read_in_real_pixels() {
        use windows_sys::Win32::Graphics::Gdi::{
            EnumDisplaySettingsW, DEVMODEW, ENUM_CURRENT_SETTINGS,
        };
        real_pixels();
        for screen in monitors() {
            let name: Vec<u16> = screen.name.encode_utf16().chain([0]).collect();
            let mut mode: DEVMODEW = unsafe { zeroed() };
            mode.dmSize = size_of::<DEVMODEW>() as u16;
            if unsafe { EnumDisplaySettingsW(name.as_ptr(), ENUM_CURRENT_SETTINGS, &mut mode) } == 0
            {
                continue;
            }
            let at = unsafe { mode.Anonymous1.Anonymous2.dmPosition };
            let r = screen.rect;
            assert_eq!(
                (r.left, r.top, r.right - r.left, r.bottom - r.top),
                (
                    at.x,
                    at.y,
                    mode.dmPelsWidth as i32,
                    mode.dmPelsHeight as i32
                ),
                "{}",
                screen.name
            );
        }
    }
    fn at(n: &str, x: i32, primary: bool) -> Screen {
        Screen {
            name: n.into(),
            rect: Rect {
                left: x,
                top: 0,
                right: x + 1920,
                bottom: 1080,
            },
            primary,
        }
    }
    fn scr(n: &str) -> Screen {
        at(n, 0, false)
    }
    fn act(n: &str, i: Option<usize>) -> ActiveInfo {
        ActiveInfo {
            name: n.into(),
            origin: i.map_or(Origin::All, Origin::Index),
            rect: scr(n).rect,
        }
    }
    fn act_o(n: &str, x: i32, o: Origin) -> ActiveInfo {
        ActiveInfo {
            name: n.into(),
            origin: o,
            rect: at(n, x, false).rect,
        }
    }
    fn wt(n: &str, i: usize, x: i32) -> Value {
        json!({"name":n,"index":i,"x":x,"y":0,"w":1920,"h":1080})
    }
    fn key(n: &str, x: i32) -> Origin {
        Origin::Key(n.into(), at(n, x, false).rect)
    }
    fn two() -> Vec<Screen> {
        vec![scr("D1"), scr("D2")]
    }
    fn three() -> Vec<Screen> {
        vec![
            at("D1", 0, true),
            at("D2", 1920, false),
            at("D3", 3840, false),
        ]
    }
    fn opened(p: &Plan) -> Vec<String> {
        p.open.iter().map(|o| o.screen.name.clone()).collect()
    }
    fn wl(v: Vec<Value>) -> Vec<Wanted> {
        v.iter().filter_map(wanted).collect()
    }
    #[test]
    fn settings() {
        assert_eq!(target(&Value::Null), Target::Index(0));
        assert_eq!(target(&json!({"monitor":5})), Target::Index(5));
        assert_eq!(target(&json!({"monitor":"all"})), Target::All);
        assert_eq!(target(&json!({"monitor":"others"})), Target::Others);
        assert!(move_close(&json!({"closeOnMove":true})));
    }
    #[test]
    fn monitors_list_has_priority_only_when_non_empty() {
        assert_eq!(target(&json!({"monitor":"all","monitors":[]})), Target::All);
        assert_eq!(
            target(&json!({"monitor":2,"monitors":[]})),
            Target::Index(2)
        );
        match target(&json!({"monitor":"all","monitors":[wt("D2",1,1920)]})) {
            Target::List(l) => {
                assert_eq!(l.len(), 1);
                assert_eq!(l[0].index, 1)
            }
            t => panic!("{t:?}"),
        }
    }
    #[test]
    fn keep_focus_defaults_to_false() {
        assert!(!keep_focus(&Value::Null));
        assert!(!keep_focus(&json!({"keepFocus":"yes"})));
        assert!(keep_focus(&json!({"keepFocus":true})));
    }
    #[test]
    fn key_falls_asleep_then_wakes_up_and_rests() {
        let mut saver = Saver::new(FakeBackend::new(two()));
        saver.contexts.insert("k".into(), json!({"monitor":0}));
        saver.display("k");
        // Premier affichage : l'écran allumé, une seule fois, sans animation.
        let (images, playing) = saver.faces(0.0, true).unwrap();
        assert_eq!((images.len(), playing), (1, false));
        let (images, playing) = saver.faces(0.1, true).unwrap();
        assert_eq!((images.len(), playing), (0, false));
        saver.nights.get_mut("k").unwrap().set(true);
        let (images, playing) = saver.faces(0.1, true).unwrap();
        assert_eq!((images.len(), playing), (1, true));
        // Une fois la nuit tombée : la même image n'est jamais renvoyée deux fois de suite.
        saver.nights.get_mut("k").unwrap().since = None;
        assert_eq!(saver.faces(1.00, true).unwrap().0.len(), 1);
        assert_eq!(saver.faces(1.05, true).unwrap().0.len(), 0);
        assert_eq!(saver.faces(1.13, true).unwrap().0.len(), 1);
        // Animations de Windows coupées : une image fixe.
        saver.nights.get_mut("k").unwrap().drawn = None;
        assert_eq!(
            saver.faces(3.0, false).unwrap(),
            (
                vec![("k".to_string(), faces::saver(1.0, 0.0).png().unwrap())],
                false
            )
        );
    }
    #[test]
    fn resolves_all_index_and_out_of_range() {
        let s = two();
        assert_eq!(targets(&Target::All, &s).len(), 2);
        assert_eq!(targets(&Target::Index(1), &s)[0].0.name, "D2");
        assert!(targets(&Target::Index(2), &s).is_empty());
    }
    #[test]
    fn resolve_by_name_and_rect() {
        let s = three();
        assert_eq!(
            resolve(&wl(vec![wt("D3", 2, 3840), wt("D2", 1, 1920)]), &s),
            [Some(2), Some(1)]
        );
        // Position first: an exact saved rectangle now occupied by a different screen wins over the saved name.
        assert_eq!(resolve(&wl(vec![wt("D2", 9, 3840)]), &s), [Some(2)]);
    }
    #[test]
    fn stale_rectangle_prefers_display_name_and_uses_current_bounds() {
        // 1.1.3: the exact rectangle wins over the name; the overlay still uses the current bounds of the screen found.
        let screens = vec![
            Screen {
                name: "DISPLAY1".into(),
                rect: Rect {
                    left: 0,
                    top: 0,
                    right: 2560,
                    bottom: 1440,
                },
                primary: true,
            },
            Screen {
                name: "DISPLAY3".into(),
                rect: Rect {
                    left: 3840,
                    top: 236,
                    right: 4355,
                    bottom: 2156,
                },
                primary: false,
            },
        ];
        let saved = json!({"mode":"on","monitors":[{"name":"DISPLAY3","index":1,"x":0,"y":0,"w":2560,"h":1440}]});
        let p = plan(&saved, &screens, &[]).unwrap();
        assert_eq!(opened(&p), ["DISPLAY1"]);
        assert_eq!(p.open[0].screen.rect, screens[0].rect);
        assert_eq!(
            p.open[0].origin,
            Origin::Key("DISPLAY3".into(), screens[0].rect)
        );
    }
    #[test]
    fn stale_rectangle_without_matching_screen_falls_back_to_name() {
        let screens = vec![
            Screen {
                name: "DISPLAY1".into(),
                rect: Rect {
                    left: 0,
                    top: 0,
                    right: 2560,
                    bottom: 1440,
                },
                primary: true,
            },
            Screen {
                name: "DISPLAY3".into(),
                rect: Rect {
                    left: 3840,
                    top: 236,
                    right: 4355,
                    bottom: 2156,
                },
                primary: false,
            },
        ];
        let saved = json!({"mode":"on","monitors":[{"name":"DISPLAY3","index":1,"x":100,"y":0,"w":2560,"h":1440}]});
        let p = plan(&saved, &screens, &[]).unwrap();
        assert_eq!(opened(&p), ["DISPLAY3"]);
        assert_eq!(p.open[0].screen.rect, screens[1].rect);
    }
    fn px(n: &str, x: i32, y: i32, w: i32, h: i32, primary: bool) -> Screen {
        Screen {
            name: n.into(),
            rect: Rect {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            primary,
        }
    }
    #[test]
    fn renumbered_primary_resolves_by_rect_not_name() {
        // Reported case: saved DISPLAY1 = 0,0 2560x1440 (main); Windows now calls the main DISPLAY3 and a left portrait screen DISPLAY1.
        let screens = vec![
            px("DISPLAY1", -1440, -411, 1440, 2560, false),
            px("DISPLAY3", 0, 0, 2560, 1440, true),
        ];
        let saved = json!({"mode":"on","monitors":[{"name":"\\\\.\\DISPLAY1","index":0,"x":0,"y":0,"w":2560,"h":1440}]});
        let l = match target(&saved) {
            Target::List(l) => l,
            t => panic!("{t:?}"),
        };
        assert_eq!(resolve(&l, &screens), [Some(1)]);
        let screens = vec![
            px("\\\\.\\DISPLAY1", -1440, -411, 1440, 2560, false),
            px("\\\\.\\DISPLAY3", 0, 0, 2560, 1440, true),
        ];
        assert_eq!(resolve(&l, &screens), [Some(1)]);
        let p = plan(&saved, &screens, &[]).unwrap();
        assert_eq!(opened(&p), ["\\\\.\\DISPLAY3"]);
    }
    #[test]
    fn off_closes_rect_resolved_screen_after_renumbering() {
        let screens = vec![
            px("DISPLAY1", -1440, -411, 1440, 2560, false),
            px("DISPLAY3", 0, 0, 2560, 1440, true),
        ];
        let saved = json!({"mode":"off","monitors":[{"name":"DISPLAY1","index":0,"x":0,"y":0,"w":2560,"h":1440}]});
        let active = [
            ActiveInfo {
                name: "DISPLAY3".into(),
                origin: Origin::Key(
                    "DISPLAY1".into(),
                    Rect {
                        left: 0,
                        top: 0,
                        right: 2560,
                        bottom: 1440,
                    },
                ),
                rect: screens[1].rect,
            },
            ActiveInfo {
                name: "DISPLAY1".into(),
                origin: Origin::All,
                rect: screens[0].rect,
            },
        ];
        let p = plan(&saved, &screens, &active).unwrap();
        assert_eq!(p.close, ["DISPLAY3"]);
    }
    #[test]
    fn unique_rect_wins_over_name_and_index() {
        let s = vec![
            px("A", 0, 0, 100, 100, true),
            px("B", 100, 0, 100, 100, false),
            px("C", 200, 0, 100, 100, false),
        ];
        let w = wl(vec![
            json!({"name":"A","index":0,"x":200,"y":0,"w":100,"h":100}),
        ]);
        assert_eq!(resolve(&w, &s), [Some(2)]);
    }
    #[test]
    fn index_is_last_resort_when_no_name_or_rect() {
        let s = vec![
            px("A", 0, 0, 100, 100, true),
            px("B", 100, 0, 100, 100, false),
        ];
        let w = wl(vec![
            json!({"name":"Z","index":1,"x":999,"y":0,"w":100,"h":100}),
        ]);
        assert_eq!(resolve(&w, &s), [Some(1)]);
    }
    #[test]
    fn resolve_by_rect_after_rename() {
        let s = vec![at("D1", 0, true), at("D7", 1920, false)];
        assert_eq!(resolve(&wl(vec![wt("D2", 1, 1920)]), &s), [Some(1)]);
    }
    #[test]
    fn resolve_by_name_after_resolution_change() {
        let s = vec![at("D1", 0, true), at("D2", 5000, false)];
        assert_eq!(resolve(&wl(vec![wt("D2", 5, 1920)]), &s), [Some(1)]);
    }
    #[test]
    fn resolve_by_index_last() {
        let s = vec![at("D1", 0, true), at("DX", 7000, false)];
        assert_eq!(resolve(&wl(vec![wt("D2", 1, 1920)]), &s), [Some(1)]);
        assert_eq!(resolve(&wl(vec![wt("D2", 4, 1920)]), &s), [None]);
    }
    #[test]
    fn two_entries_never_resolve_to_the_same_screen() {
        let s = three();
        assert_eq!(
            resolve(&wl(vec![wt("D2", 1, 1920), wt("D2", 1, 1920)]), &s),
            [Some(1), None]
        );
    }
    #[test]
    fn others_never_includes_the_primary() {
        for s in [
            three(),
            vec![
                at("D1", 0, false),
                at("D2", 1920, true),
                at("D3", 3840, false),
            ],
        ] {
            let p = plan(&json!({"mode":"on","monitor":"others"}), &s, &[]).unwrap();
            assert_eq!(p.open.len(), 2);
            assert!(p
                .open
                .iter()
                .all(|o| !o.screen.primary && o.origin == Origin::Others));
            let p = plan(&json!({"monitor":"others"}), &s, &[]).unwrap();
            assert!(p.open.iter().all(|o| !o.screen.primary));
        }
    }
    #[test]
    fn others_with_only_the_primary_alerts() {
        let p = plan(
            &json!({"mode":"on","monitor":"others"}),
            &[at("D1", 0, true)],
            &[],
        )
        .unwrap();
        assert!(p.alert && p.open.is_empty());
    }
    #[test]
    fn off_others_closes_after_renumbering() {
        // D2 was a secondary screen when opened; now D2 became the primary and D3 appeared.
        let now = vec![at("D3", 0, false), at("D2", 1920, true)];
        let a = [
            act_o("D2", 1920, Origin::Others),
            act_o("D4", 3840, Origin::Others),
        ];
        let p = plan(&json!({"mode":"off","monitor":"others"}), &now, &a).unwrap();
        assert_eq!(p.close, ["D2", "D4"]);
        assert!(p.open.is_empty() && !p.alert);
        // a non-primary overlay opened by another key is closed too
        let p = plan(
            &json!({"mode":"off","monitor":"others"}),
            &now,
            &[act_o("D3", 0, key("D3", 0))],
        )
        .unwrap();
        assert_eq!(p.close, ["D3"]);
    }
    #[test]
    fn primary_targets_only_the_primary_in_any_position() {
        for s in [
            three(),
            vec![
                at("D1", 0, false),
                at("D2", 1920, true),
                at("D3", 3840, false),
            ],
            vec![
                at("D1", 0, false),
                at("D2", 1920, false),
                at("D3", 3840, true),
            ],
        ] {
            let p = plan(&json!({"mode":"on","monitor":"primary"}), &s, &[]).unwrap();
            assert_eq!(p.open.len(), 1);
            assert!(p.open[0].screen.primary && p.open[0].origin == Origin::Primary);
        }
        assert_eq!(target(&json!({"monitor":"primary"})), Target::Primary);
    }
    #[test]
    fn off_primary_closes_after_renumbering() {
        // D1 was primary when opened; now D3 is primary and D1 is secondary.
        let now = vec![at("D1", 0, false), at("D3", 1920, true)];
        let p = plan(
            &json!({"mode":"off","monitor":"primary"}),
            &now,
            &[act_o("D1", 0, Origin::Primary)],
        )
        .unwrap();
        assert_eq!(p.close, ["D1"]);
        let p = plan(
            &json!({"mode":"off","monitor":"primary"}),
            &now,
            &[act_o("D3", 1920, key("D3", 1920))],
        )
        .unwrap();
        assert_eq!(p.close, ["D3"]);
        let p = plan(&json!({"mode":"toggle","monitor":"primary"}), &now, &[]).unwrap();
        assert_eq!(p.open.len(), 1);
        assert_eq!(p.open[0].screen.name, "D3");
    }
    #[test]
    fn list_with_two_of_three_covers_only_two() {
        let s = three();
        let m = json!({"mode":"on","monitors":[wt("D1",0,0),wt("D3",2,3840)]});
        let p = plan(&m, &s, &[]).unwrap();
        assert_eq!(opened(&p), ["D1", "D3"]);
        let p = plan(
            &m,
            &s,
            &[
                act_o("D1", 0, key("D1", 0)),
                act_o("D3", 3840, key("D3", 3840)),
            ],
        )
        .unwrap();
        assert_eq!(p, Plan::default());
    }
    #[test]
    fn off_list_closes_what_on_list_opened_even_if_names_changed() {
        let m_on = json!({"mode":"on","monitors":[wt("D2",1,1920)]});
        let p = plan(&m_on, &three(), &[]).unwrap();
        assert_eq!(opened(&p), ["D2"]);
        let a = ActiveInfo {
            name: "D2".into(),
            origin: p.open[0].origin.clone(),
            rect: p.open[0].screen.rect,
        };
        let now = vec![at("D1", 0, true), at("D9", 9000, false)];
        let p = plan(
            &json!({"mode":"off","monitors":[wt("D2",1,1920)]}),
            &now,
            &[a.clone()],
        )
        .unwrap();
        assert_eq!(p.close, ["D2"]);
        assert!(p.open.is_empty() && !p.alert);
        let p = plan(
            &json!({"mode":"toggle","monitors":[wt("D2",1,1920)]}),
            &now,
            &[a],
        )
        .unwrap();
        assert_eq!(p.close, ["D2"]);
    }
    #[test]
    fn off_list_leaves_unrelated_overlays() {
        let p = plan(
            &json!({"mode":"off","monitors":[wt("D2",1,1920)]}),
            &three(),
            &[act_o("D3", 3840, key("D3", 3840))],
        )
        .unwrap();
        assert_eq!(p, Plan::default());
    }
    #[test]
    fn list_without_resolved_target_alerts() {
        let p = plan(
            &json!({"mode":"on","monitors":[wt("Z",8,99999)]}),
            &two(),
            &[],
        )
        .unwrap();
        assert!(p.alert);
        let p = plan(&json!({"mode":"on","monitors":[{"bad":true}]}), &two(), &[]).unwrap();
        assert!(p.alert && p.open.is_empty());
    }
    #[test]
    fn legacy_settings_toggle_screen_zero() {
        let s = two();
        assert_eq!(mode(&Value::Null), Mode::Toggle);
        let p = plan(&json!({}), &s, &[]).unwrap();
        assert_eq!(opened(&p), ["D1"]);
        assert!(p.close.is_empty() && !p.alert);
        let p = plan(&json!({}), &s, &[act("D1", Some(0))]).unwrap();
        assert_eq!(p.close, ["D1"]);
        assert!(p.open.is_empty());
    }
    #[test]
    fn on_is_idempotent_and_never_duplicates_a_screen() {
        let s = two();
        let p = plan(&json!({"mode":"on","monitor":1}), &s, &[act("D2", Some(1))]).unwrap();
        assert_eq!(p, Plan::default());
        let p = plan(
            &json!({"mode":"on","monitor":"all"}),
            &s,
            &[act("D1", Some(0))],
        )
        .unwrap();
        assert_eq!(opened(&p), ["D2"]);
        assert_eq!(p.open[0].origin, Origin::All);
        let p = plan(
            &json!({"mode":"on","monitor":"all"}),
            &s,
            &[act("D1", None), act("D2", None)],
        )
        .unwrap();
        assert_eq!(p, Plan::default());
    }
    #[test]
    fn off_closes_by_index_after_screen_name_changed() {
        let now = vec![scr("D3"), scr("D2")];
        let p = plan(
            &json!({"mode":"off","monitor":0}),
            &now,
            &[act("D1", Some(0))],
        )
        .unwrap();
        assert_eq!(p.close, ["D1"]);
        assert!(p.open.is_empty() && !p.alert);
    }
    #[test]
    fn off_with_missing_index_still_closes_without_alert() {
        let p = plan(
            &json!({"mode":"off","monitor":3}),
            &two(),
            &[act("D9", Some(3))],
        )
        .unwrap();
        assert_eq!(p.close, ["D9"]);
        assert!(!p.alert);
    }
    #[test]
    fn off_all_closes_everything_and_opens_nothing() {
        let p = plan(
            &json!({"mode":"off","monitor":"all"}),
            &two(),
            &[act("D1", Some(0)), act("OLD", Some(7))],
        )
        .unwrap();
        assert_eq!(p.close.len(), 2);
        assert!(p.open.is_empty());
        assert_eq!(
            plan(&json!({"mode":"off","monitor":"all"}), &two(), &[]).unwrap(),
            Plan::default()
        );
    }
    #[test]
    fn off_does_not_touch_other_screens() {
        let p = plan(
            &json!({"mode":"off","monitor":0}),
            &two(),
            &[act("D2", Some(1))],
        )
        .unwrap();
        assert_eq!(p, Plan::default());
    }
    #[test]
    fn toggle_closes_when_a_match_exists_otherwise_opens() {
        let s = two();
        let p = plan(
            &json!({"mode":"toggle","monitor":"all"}),
            &s,
            &[act("D2", Some(1))],
        )
        .unwrap();
        assert_eq!(p.close, ["D2"]);
        assert!(p.open.is_empty());
        let p = plan(&json!({"mode":"toggle","monitor":"all"}), &s, &[]).unwrap();
        assert_eq!(opened(&p), ["D1", "D2"]);
        let p = plan(&json!({"monitor":1}), &s, &[act("D1", Some(0))]).unwrap();
        assert_eq!(opened(&p), ["D2"]);
    }
    #[test]
    fn invalid_index_without_overlay_alerts() {
        for m in ["on", "off", "toggle"] {
            let p = plan(&json!({"mode":m,"monitor":9}), &two(), &[]).unwrap();
            assert!(p.alert && p.open.is_empty() && p.close.is_empty());
        }
    }
    #[test]
    fn covered_label_follows_matching() {
        let s = two();
        assert!(matching(&Target::All, &s, &[]).is_empty());
        assert!(!matching(&Target::All, &s, &[act("D1", Some(0))]).is_empty());
        assert!(!matching(&Target::Index(1), &s, &[act("D2", None)]).is_empty());
        assert!(matching(&Target::Index(1), &s, &[act("D1", Some(0))]).is_empty());
    }
    #[test]
    fn invalid_mode_does_not_activate() {
        assert!(mode_checked(&json!({"mode":"invalid"})).is_err());
        assert!(plan(&json!({"mode":"invalid"}), &two(), &[]).is_err());
    }
    #[test]
    fn auto_on_claims_only_new_screens_and_is_idempotent() {
        let screens = two();
        let manual = [act("D1", None)];
        let first = plan_for(
            &json!({"mode":"on","monitor":"all"}),
            &screens,
            &manual,
            &[],
            Source::Auto,
        )
        .unwrap();
        assert_eq!(opened(&first), ["D2"]);
        assert!(first.relinquish.is_empty());
        let both = [act("D1", None), act("D2", None)];
        let again = plan_for(
            &json!({"mode":"on","monitor":"all"}),
            &screens,
            &both,
            &["D2".into()],
            Source::Auto,
        )
        .unwrap();
        assert_eq!(again, Plan::default());
    }
    #[test]
    fn manual_action_relinquishes_auto_even_when_it_keeps_the_mask() {
        let active = [act("D1", None)];
        let owned = ["D1".into()];
        let close = plan_for(
            &json!({"mode":"toggle","monitor":0}),
            &two(),
            &active,
            &owned,
            Source::Manual,
        )
        .unwrap();
        assert_eq!(close.close, ["D1"]);
        assert_eq!(close.relinquish, ["D1"]);
        let keep = plan_for(
            &json!({"mode":"on","monitor":0}),
            &two(),
            &active,
            &owned,
            Source::Manual,
        )
        .unwrap();
        assert!(keep.close.is_empty() && keep.open.is_empty());
        assert_eq!(keep.relinquish, ["D1"]);
    }
    #[test]
    fn auto_off_and_unknown_only_close_owned_screens() {
        let active = [act("D1", None), act("D2", None)];
        let owned = ["D2".into()];
        for source in [Source::Auto, Source::Unknown] {
            let off = plan_for(
                &json!({"mode":"off","monitor":"all"}),
                &two(),
                &active,
                &owned,
                source,
            )
            .unwrap();
            assert_eq!(off.close, ["D2"]);
            assert_eq!(off.relinquish, ["D2"]);
        }
        let empty = plan_for(
            &json!({"mode":"off","monitor":"all"}),
            &two(),
            &active,
            &[],
            Source::Unknown,
        )
        .unwrap();
        assert_eq!(empty, Plan::default());
    }
    #[test]
    fn partial_auto_failure_rolls_back_only_its_creations() {
        let active = [act("D1", None)];
        let p = plan_for(
            &json!({"mode":"on","monitor":"all"}),
            &three(),
            &active,
            &[],
            Source::Auto,
        )
        .unwrap();
        assert_eq!(opened(&p), ["D2", "D3"]);
        assert_eq!(rollback_created(&p, &["D2".into()]), ["D2"]);
        assert!(rollback_created(&p, &[]).is_empty());
    }
    #[test]
    fn paired_requests_refuse_replay_and_mismatched_up() {
        let event = |name: &str, id: &str, source: &str| {
            Event::parse(&json!({"event":name,"context":"ctx","action":"oled","payload":{"novydeckAction":{"version":1,"requestId":id,"source":source}}}).to_string()).unwrap()
        };
        let mut presses = Presses::default();
        assert_eq!(
            presses
                .accept(&event("keyDown", "id", "manual"), true)
                .unwrap(),
            None
        );
        assert!(presses
            .accept(&event("keyUp", "wrong", "manual"), true)
            .is_err());
        assert!(presses
            .accept(&event("keyUp", "id", "manual"), true)
            .is_err());
        assert!(presses
            .accept(&event("keyDown", "id", "manual"), true)
            .is_err());
        assert_eq!(
            presses
                .accept(&event("keyDown", "next", "manual"), true)
                .unwrap(),
            None
        );
        assert_eq!(
            presses
                .accept(&event("keyUp", "next", "manual"), true)
                .unwrap()
                .unwrap()
                .source,
            ActionSource::Manual
        );
        assert!(presses
            .accept(&event("keyUp", "next", "manual"), true)
            .is_err());
        assert!(presses
            .accept(&event("keyDown", "auto", "auto"), false)
            .is_err());
        assert!(presses
            .accept(&event("keyUp", "auto", "auto"), false)
            .is_err());
        assert!(presses
            .accept(&event("keyDown", "bad id", "manual"), true)
            .is_err());
        assert!(presses
            .accept(&event("keyUp", "bad id", "manual"), true)
            .is_err());
        assert_eq!(
            presses
                .accept(&event("keyDown", "auto", "auto"), true)
                .unwrap(),
            None
        );
        assert_eq!(
            presses
                .accept(&event("keyUp", "auto", "auto"), true)
                .unwrap()
                .unwrap()
                .source,
            ActionSource::Auto
        );
        let legacy =
            Event::parse(r#"{"event":"keyUp","context":"ctx","action":"oled","payload":{}}"#)
                .unwrap();
        assert_eq!(presses.accept(&legacy, false).unwrap(), None);
    }
    use std::{cell::RefCell, rc::Rc};
    struct FakeHandle {
        name: String,
    }
    struct FakeBackend {
        screens: Vec<Screen>,
        fail_open: HashMap<String, &'static str>,
        fail_close: HashMap<String, &'static str>,
        finished: BTreeSet<String>,
        log: Vec<String>,
        timeline: Rc<RefCell<Vec<String>>>,
    }
    impl FakeBackend {
        fn new(screens: Vec<Screen>) -> Self {
            Self {
                screens,
                fail_open: HashMap::new(),
                fail_close: HashMap::new(),
                finished: BTreeSet::new(),
                log: Vec::new(),
                timeline: Rc::new(RefCell::new(Vec::new())),
            }
        }
    }
    impl Backend for FakeBackend {
        type Handle = FakeHandle;
        fn screens(&mut self) -> Vec<Screen> {
            self.screens.clone()
        }
        fn open(&mut self, screen: Screen, _style: Style) -> Result<Self::Handle, &'static str> {
            let entry = format!("open:{}", screen.name);
            self.log.push(entry.clone());
            self.timeline.borrow_mut().push(entry);
            if let Some(code) = self.fail_open.get(&screen.name) {
                return Err(*code);
            }
            Ok(FakeHandle { name: screen.name })
        }
        fn close(
            &mut self,
            name: &str,
            handle: Self::Handle,
        ) -> Result<(), (Self::Handle, &'static str)> {
            let entry = format!("close:{name}");
            self.log.push(entry.clone());
            self.timeline.borrow_mut().push(entry);
            if let Some(code) = self.fail_close.get(name) {
                return Err((handle, *code));
            }
            Ok(())
        }
        fn is_finished(&self, handle: &Self::Handle) -> bool {
            self.finished.contains(&handle.name)
        }
    }
    struct FakeSink {
        capable: bool,
        announced: bool,
        acks: Vec<Value>,
        alerts: Vec<String>,
        timeline: Rc<RefCell<Vec<String>>>,
    }
    impl FakeSink {
        fn new(capable: bool) -> Self {
            Self {
                capable,
                announced: false,
                acks: Vec::new(),
                alerts: Vec::new(),
                timeline: Rc::new(RefCell::new(Vec::new())),
            }
        }
        fn with_timeline(capable: bool, timeline: Rc<RefCell<Vec<String>>>) -> Self {
            Self {
                capable,
                announced: false,
                acks: Vec::new(),
                alerts: Vec::new(),
                timeline,
            }
        }
    }
    impl Sink for FakeSink {
        fn action_ack_capable(&self) -> bool {
            self.capable
        }
        fn announce_action_ack(&mut self) -> Result<(), String> {
            if self.capable {
                self.announced = true;
            }
            Ok(())
        }
        fn send_ack(&mut self, message: Value) -> Result<(), String> {
            if let Some(id) = message["payload"]["requestId"].as_str() {
                self.timeline.borrow_mut().push(format!("ack:{id}"));
            }
            self.acks.push(message);
            Ok(())
        }
        fn inspector(&mut self, _ctx: &str, _payload: Value) -> Result<(), String> {
            Ok(())
        }
        fn alert(&mut self, ctx: &str) -> Result<(), String> {
            self.alerts.push(ctx.into());
            Ok(())
        }
    }
    /// Mirrors host `action_ack_result` and correlation checks in `plugin_runtime.rs`.
    fn host_action_ack_result(
        value: &Value,
        ctx: &str,
        action: &str,
        request_id: &str,
    ) -> Result<Vec<String>, String> {
        assert_eq!(value["event"].as_str(), Some("novydeckActionAck"));
        assert_eq!(value["context"].as_str(), Some(ctx));
        assert_eq!(value["action"].as_str(), Some(action));
        let payload = &value["payload"];
        assert_eq!(payload["version"], 1);
        assert_eq!(payload["requestId"].as_str(), Some(request_id));
        let screens = payload["ownedScreens"]
            .as_array()
            .filter(|items| items.len() <= 32)
            .and_then(|items| {
                items
                    .iter()
                    .map(|item| {
                        item.as_str()
                            .filter(|s| !s.is_empty() && s.len() <= 128)
                            .map(str::to_owned)
                    })
                    .collect::<Option<Vec<_>>>()
            })
            .ok_or_else(|| "ACK plugin invalide".to_owned())?;
        if payload["ok"] == true {
            Ok(screens)
        } else if payload["ok"] == false {
            Err("Action refusée par le plugin".into())
        } else {
            Err("ACK plugin invalide".into())
        }
    }
    fn ev(name: &str, ctx: &str, action: &str, payload: Value) -> Event {
        Event::parse(
            &json!({"event":name,"context":ctx,"action":action,"payload":payload}).to_string(),
        )
        .unwrap()
    }
    fn appear(saver: &mut Saver<FakeBackend>, sink: &mut FakeSink, ctx: &str, settings: Value) {
        saver
            .handle_event(
                ev("willAppear", ctx, "oled", json!({"settings":settings})),
                sink,
            )
            .unwrap();
    }
    fn press(
        saver: &mut Saver<FakeBackend>,
        sink: &mut FakeSink,
        ctx: &str,
        id: &str,
        source: &str,
    ) {
        let payload = json!({"novydeckAction":{"version":1,"requestId":id,"source":source}});
        saver
            .handle_event(ev("keyDown", ctx, "oled", payload.clone()), sink)
            .unwrap();
        saver
            .handle_event(ev("keyUp", ctx, "oled", payload), sink)
            .unwrap();
    }
    #[test]
    fn auto_on_emits_ack_after_real_window_creation_and_matches_host_format() {
        let backend = FakeBackend::new(two());
        let timeline = Rc::clone(&backend.timeline);
        let mut saver = Saver::new(backend);
        let mut sink = FakeSink::with_timeline(true, Rc::clone(&timeline));
        saver
            .handle_event(
                ev("novydeckCapabilities", "", "", json!({"actionAck":1})),
                &mut sink,
            )
            .unwrap();
        assert!(sink.announced);
        appear(
            &mut saver,
            &mut sink,
            "ctx-auto",
            json!({"mode":"on","monitor":"all"}),
        );
        press(&mut saver, &mut sink, "ctx-auto", "req-1", "auto");
        assert_eq!(*timeline.borrow(), vec!["open:D1", "open:D2", "ack:req-1"]);
        assert_eq!(sink.acks.len(), 1);
        assert_eq!(
            host_action_ack_result(&sink.acks[0], "ctx-auto", "oled", "req-1").unwrap(),
            vec!["D1", "D2"]
        );
        assert!(sink.acks[0]["payload"].get("error").is_none());
        assert!(sink.alerts.is_empty());
    }
    #[test]
    fn manual_before_auto_prevents_auto_ownership_and_auto_off_preserves_manual() {
        let mut saver = Saver::new(FakeBackend::new(two()));
        let mut sink = FakeSink::new(true);
        appear(
            &mut saver,
            &mut sink,
            "ctx-man",
            json!({"mode":"on","monitor":0}),
        );
        appear(
            &mut saver,
            &mut sink,
            "ctx-auto-on",
            json!({"mode":"on","monitor":"all"}),
        );
        appear(
            &mut saver,
            &mut sink,
            "ctx-auto-off",
            json!({"mode":"off","monitor":"all"}),
        );
        press(&mut saver, &mut sink, "ctx-man", "m-1", "manual");
        assert_eq!(
            host_action_ack_result(&sink.acks[0], "ctx-man", "oled", "m-1").unwrap(),
            Vec::<String>::new()
        );
        press(&mut saver, &mut sink, "ctx-auto-on", "a-1", "auto");
        assert_eq!(
            host_action_ack_result(&sink.acks[1], "ctx-auto-on", "oled", "a-1").unwrap(),
            vec!["D2"]
        );
        assert!(saver.active.contains_key("D1") && saver.active.contains_key("D2"));
        press(&mut saver, &mut sink, "ctx-auto-off", "a-2", "auto");
        assert_eq!(
            host_action_ack_result(&sink.acks[2], "ctx-auto-off", "oled", "a-2").unwrap(),
            Vec::<String>::new()
        );
        assert!(saver.active.contains_key("D1"));
        assert!(!saver.active.contains_key("D2"));
    }
    #[test]
    fn manual_after_auto_relinquishes_ownership_on_keep_and_close() {
        let mut saver = Saver::new(FakeBackend::new(two()));
        let mut sink = FakeSink::new(true);
        appear(
            &mut saver,
            &mut sink,
            "ctx-auto-on",
            json!({"mode":"on","monitor":"all"}),
        );
        appear(
            &mut saver,
            &mut sink,
            "ctx-auto-off",
            json!({"mode":"off","monitor":"all"}),
        );
        appear(
            &mut saver,
            &mut sink,
            "ctx-man-on",
            json!({"mode":"on","monitor":0}),
        );
        appear(
            &mut saver,
            &mut sink,
            "ctx-man-toggle",
            json!({"mode":"toggle","monitor":1}),
        );
        press(&mut saver, &mut sink, "ctx-auto-on", "a-1", "auto");
        assert_eq!(
            host_action_ack_result(&sink.acks[0], "ctx-auto-on", "oled", "a-1").unwrap(),
            vec!["D1", "D2"]
        );
        // Manual ON keeps D1 masked but takes ownership away from auto.
        press(&mut saver, &mut sink, "ctx-man-on", "m-1", "manual");
        assert_eq!(
            host_action_ack_result(&sink.acks[1], "ctx-man-on", "oled", "m-1").unwrap(),
            vec!["D2"]
        );
        assert!(saver.active.contains_key("D1"));
        // Manual toggle closes D2 and removes it from auto ownership.
        press(&mut saver, &mut sink, "ctx-man-toggle", "m-2", "manual");
        assert_eq!(
            host_action_ack_result(&sink.acks[2], "ctx-man-toggle", "oled", "m-2").unwrap(),
            Vec::<String>::new()
        );
        assert!(!saver.active.contains_key("D2"));
        // Auto OFF must not close D1 because manual took ownership.
        press(&mut saver, &mut sink, "ctx-auto-off", "a-2", "auto");
        assert_eq!(
            host_action_ack_result(&sink.acks[3], "ctx-auto-off", "oled", "a-2").unwrap(),
            Vec::<String>::new()
        );
        assert!(saver.active.contains_key("D1"));
    }
    #[test]
    fn partial_auto_failure_rolls_back_only_new_windows_and_reports_error_ack() {
        let mut backend = FakeBackend::new(three());
        backend
            .fail_open
            .insert("D3".into(), "WINDOW_POSITION_FAILED");
        let mut saver = Saver::new(backend);
        let mut sink = FakeSink::new(true);
        appear(
            &mut saver,
            &mut sink,
            "ctx-man",
            json!({"mode":"on","monitor":0}),
        );
        appear(
            &mut saver,
            &mut sink,
            "ctx-auto",
            json!({"mode":"on","monitor":"all"}),
        );
        press(&mut saver, &mut sink, "ctx-man", "m-1", "manual");
        press(&mut saver, &mut sink, "ctx-auto", "a-1", "auto");
        assert!(saver.active.contains_key("D1"));
        assert!(!saver.active.contains_key("D2"));
        assert!(!saver.active.contains_key("D3"));
        assert_eq!(
            saver.backend.log,
            ["open:D1", "open:D2", "open:D3", "close:D2"]
        );
        let ack = &sink.acks[1];
        assert!(host_action_ack_result(ack, "ctx-auto", "oled", "a-1").is_err());
        assert_eq!(ack["payload"]["ok"], false);
        assert_eq!(ack["payload"]["ownedScreens"], json!([]));
        assert_eq!(ack["payload"]["error"], "WINDOW_POSITION_FAILED");
        assert_eq!(sink.alerts, ["ctx-auto"]);
        // If rollback itself fails, remaining owned screens stay reported for reconciliation.
        saver
            .backend
            .fail_close
            .insert("D2".into(), "WINDOW_CLOSE_FAILED");
        press(&mut saver, &mut sink, "ctx-auto", "a-2", "auto");
        let ack2 = &sink.acks[2];
        assert!(host_action_ack_result(ack2, "ctx-auto", "oled", "a-2").is_err());
        assert_eq!(ack2["payload"]["ok"], false);
        assert_eq!(ack2["payload"]["ownedScreens"], json!(["D2"]));
        assert_eq!(ack2["payload"]["error"], "WINDOW_POSITION_FAILED");
    }
    #[test]
    fn auto_off_close_failure_keeps_remaining_owned_screen_in_error_ack() {
        let mut saver = Saver::new(FakeBackend::new(two()));
        let mut sink = FakeSink::new(true);
        appear(
            &mut saver,
            &mut sink,
            "ctx-on",
            json!({"mode":"on","monitor":"all"}),
        );
        appear(
            &mut saver,
            &mut sink,
            "ctx-off",
            json!({"mode":"off","monitor":"all"}),
        );
        press(&mut saver, &mut sink, "ctx-on", "a-1", "auto");
        saver
            .backend
            .fail_close
            .insert("D2".into(), "WINDOW_CLOSE_FAILED");
        press(&mut saver, &mut sink, "ctx-off", "a-2", "auto");
        assert!(!saver.active.contains_key("D1"));
        assert!(saver.active.contains_key("D2"));
        let ack = &sink.acks[1];
        assert!(host_action_ack_result(ack, "ctx-off", "oled", "a-2").is_err());
        assert_eq!(ack["payload"]["ownedScreens"], json!(["D2"]));
        assert_eq!(ack["payload"]["error"], "WINDOW_CLOSE_FAILED");
    }
    #[test]
    fn duplicate_request_id_is_idempotent_without_second_effect_or_ack() {
        let mut saver = Saver::new(FakeBackend::new(two()));
        let mut sink = FakeSink::new(true);
        appear(
            &mut saver,
            &mut sink,
            "ctx-on",
            json!({"mode":"on","monitor":0}),
        );
        press(&mut saver, &mut sink, "ctx-on", "dup-1", "auto");
        let ops = saver.backend.log.len();
        press(&mut saver, &mut sink, "ctx-on", "dup-1", "auto");
        saver
            .handle_event(
                ev(
                    "keyUp",
                    "ctx-on",
                    "oled",
                    json!({"novydeckAction":{"version":1,"requestId":"dup-1","source":"auto"}}),
                ),
                &mut sink,
            )
            .unwrap();
        assert_eq!(saver.backend.log.len(), ops);
        assert_eq!(sink.acks.len(), 1);
    }
    #[test]
    fn legacy_host_without_novydeck_action_keeps_manual_behavior_and_emits_no_ack() {
        let mut saver = Saver::new(FakeBackend::new(two()));
        let mut sink = FakeSink::new(false);
        appear(&mut saver, &mut sink, "ctx-legacy", json!({"monitor":0}));
        saver
            .handle_event(ev("keyDown", "ctx-legacy", "oled", json!({})), &mut sink)
            .unwrap();
        saver
            .handle_event(ev("keyUp", "ctx-legacy", "oled", json!({})), &mut sink)
            .unwrap();
        assert!(saver.active.contains_key("D1"));
        assert!(saver.owned.is_empty());
        assert!(sink.acks.is_empty());
        saver
            .handle_event(ev("keyDown", "ctx-legacy", "oled", json!({})), &mut sink)
            .unwrap();
        saver
            .handle_event(ev("keyUp", "ctx-legacy", "oled", json!({})), &mut sink)
            .unwrap();
        assert!(!saver.active.contains_key("D1"));
        assert!(sink.acks.is_empty());
        // Auto action without negotiated capability is refused without side effects or ACK.
        press(&mut saver, &mut sink, "ctx-legacy", "a-no-cap", "auto");
        assert!(saver.active.is_empty());
        assert!(sink.acks.is_empty());
    }
    #[test]
    fn auto_error_paths_emit_short_non_sensitive_error_ack() {
        let mut saver = Saver::new(FakeBackend::new(two()));
        let mut sink = FakeSink::new(true);
        // Unknown context
        press(&mut saver, &mut sink, "ctx-missing", "e-1", "auto");
        assert_eq!(sink.acks[0]["payload"]["error"], "UNKNOWN_CONTEXT");
        assert!(host_action_ack_result(&sink.acks[0], "ctx-missing", "oled", "e-1").is_err());
        // Invalid settings mode
        appear(
            &mut saver,
            &mut sink,
            "ctx-bad",
            json!({"mode":"secret-token-value"}),
        );
        press(&mut saver, &mut sink, "ctx-bad", "e-2", "auto");
        assert_eq!(sink.acks[1]["payload"]["error"], "INVALID_SETTINGS");
        assert!(!sink.acks[1].to_string().contains("secret-token-value"));
        // Missing target
        appear(
            &mut saver,
            &mut sink,
            "ctx-none",
            json!({"mode":"on","monitor":9}),
        );
        press(&mut saver, &mut sink, "ctx-none", "e-3", "auto");
        assert_eq!(sink.acks[2]["payload"]["error"], "NO_TARGET");
        assert!(host_action_ack_result(&sink.acks[2], "ctx-none", "oled", "e-3").is_err());
        // Exceeding 32 auto-owned screens rolls back and reports TOO_MANY_SCREENS.
        let many = (0..33)
            .map(|i| at(&format!("S{i}"), i * 100, i == 0))
            .collect();
        let mut big = Saver::new(FakeBackend::new(many));
        let mut big_sink = FakeSink::new(true);
        appear(
            &mut big,
            &mut big_sink,
            "ctx-big",
            json!({"mode":"on","monitor":"all"}),
        );
        press(&mut big, &mut big_sink, "ctx-big", "e-4", "auto");
        assert!(big.active.is_empty());
        assert!(big.owned.is_empty());
        assert_eq!(big_sink.acks[0]["payload"]["error"], "TOO_MANY_SCREENS");
        assert!(host_action_ack_result(&big_sink.acks[0], "ctx-big", "oled", "e-4").is_err());
    }
    #[test]
    fn user_dismissed_overlay_is_pruned_from_ownership_on_tick() {
        let mut saver = Saver::new(FakeBackend::new(two()));
        let mut sink = FakeSink::new(true);
        appear(
            &mut saver,
            &mut sink,
            "ctx-on",
            json!({"mode":"on","monitor":"all"}),
        );
        appear(
            &mut saver,
            &mut sink,
            "ctx-off",
            json!({"mode":"off","monitor":"all"}),
        );
        press(&mut saver, &mut sink, "ctx-on", "a-1", "auto");
        saver.backend.finished.insert("D1".into());
        saver.handle_tick();
        assert!(!saver.active.contains_key("D1"));
        assert_eq!(saver.owned_list(), vec!["D2"]);
        press(&mut saver, &mut sink, "ctx-off", "a-2", "auto");
        assert_eq!(
            host_action_ack_result(&sink.acks[1], "ctx-off", "oled", "a-2").unwrap(),
            Vec::<String>::new()
        );
        assert!(saver.active.is_empty());
    }
}
