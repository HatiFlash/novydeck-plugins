//! Ce que les touches demandent à la caméra. Un seul fil lui parle : l'interface n'attend jamais.
use crate::{
    camera::{self, Camera, Control, Level, BRIGHTNESS, EXPOSURE, FOCUS, SETTINGS, ZOOM},
    light::{self, Rgb},
};
use novydeck_sdk::tr;
use serde_json::{json, Value};
use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    path::PathBuf,
    sync::mpsc::{Receiver, RecvTimeoutError, Sender},
    time::{Duration, Instant},
};

/// Rythme de relecture : un changement fait dans EMEET Studio arrive vite sur les touches.
const LOOK: Duration = Duration::from_millis(1500);
/// Le voyant change rarement et passe par une autre commande.
const LOOK_LIGHT: Duration = Duration::from_secs(5);

/// Temps que prend un changement d'objectif, mesuré jusqu'à 1,2 s.
const TURN: Duration = Duration::from_millis(1400);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// Part de l'étendue du réglage à ajouter, de -1 à 1.
    By(f32),
    /// Place entre les bornes, de 0 à 1.
    To(f32),
    /// Passe de l'automatique au manuel, et retour.
    Auto,
    Normal,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Light {
    Set(Rgb),
    Toggle(Rgb),
    Cycle(Vec<Rgb>),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// `Some(true)` : téléobjectif ; `None` : l'autre.
    Lens(Option<bool>),
    Adjust(Control, Change),
    Light(Light),
    /// `Some(true)` : image noire ; `None` : l'autre.
    Cut(Option<bool>),
    Reset,
}
pub enum Ask {
    /// Ce que montrent les touches visibles.
    Watch(BTreeSet<Control>, bool),
    Do(String, Order),
}
/// Ce que la caméra dit d'elle-même.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub name: Option<String>,
    pub levels: HashMap<Control, Level>,
    pub light: Option<Rgb>,
}
impl View {
    pub fn tele(&self) -> Option<bool> {
        self.levels.get(&ZOOM).map(is_tele)
    }
    pub fn cut(&self) -> Option<bool> {
        Some(is_dark(
            self.levels.get(&EXPOSURE)?,
            self.levels.get(&BRIGHTNESS)?,
        ))
    }
}
pub enum Tell {
    View(View),
    Done(String, Result<(), String>),
}
fn is_tele(zoom: &Level) -> bool {
    zoom.value * 2 >= zoom.min + zoom.max
}
/// Exposition et luminosité au plus bas : l'image est noire (0,4 sur 255 mesuré sur une C60E).
fn is_dark(exposure: &Level, brightness: &Level) -> bool {
    !exposure.auto && exposure.value == exposure.min && brightness.value == brightness.min
}

pub trait Device {
    fn get(&self, control: Control) -> Result<Level, String>;
    fn set(&self, control: Control, value: i32, auto: bool) -> Result<(), String>;
    fn color(&self) -> Result<Rgb, String>;
    fn set_color(&self, rgb: Rgb) -> Result<(), String>;
}
/// La caméra, et ce que les touches montrent d'elle : un ordre accepté s'y voit sans attendre la
/// relecture.
struct Echo<'a> {
    camera: &'a Camera,
    view: RefCell<View>,
    /// L'objectif vient de changer : la caméra ne répond pas avant une seconde environ.
    turning: bool,
}
impl Device for Echo<'_> {
    fn get(&self, control: Control) -> Result<Level, String> {
        if control == ZOOM && self.turning {
            if let Some(level) = self.view.borrow().levels.get(&ZOOM) {
                return Ok(*level);
            }
        }
        let level = self.camera.get(control)?;
        self.view.borrow_mut().levels.insert(control, level);
        Ok(level)
    }
    fn set(&self, control: Control, value: i32, auto: bool) -> Result<(), String> {
        self.camera.set(control, value, auto)?;
        if let Some(level) = self.view.borrow_mut().levels.get_mut(&control) {
            (level.value, level.auto) = (value, auto);
        }
        Ok(())
    }
    fn color(&self) -> Result<Rgb, String> {
        light::color(&self.camera.path)
    }
    fn set_color(&self, rgb: Rgb) -> Result<(), String> {
        light::set_color(&self.camera.path, rgb)?;
        self.view.borrow_mut().light = Some(rgb);
        Ok(())
    }
}

/// Exposition et luminosité d'avant l'image noire : valeur, automatique.
pub type Kept = [(i32, bool); 2];

/// La valeur d'abord, l'automatique ensuite : la caméra ignore une valeur reçue en automatique.
fn put(device: &impl Device, control: Control, value: i32, auto: bool) -> Result<(), String> {
    device.set(control, value, false)?;
    if auto {
        device.set(control, value, true)?;
    }
    Ok(())
}
fn normal(device: &impl Device, control: Control, level: &Level) -> Result<(), String> {
    put(device, control, level.normal, level.can_auto)
}
fn target(control: Control, level: &Level, change: Change) -> (i32, bool) {
    // En automatique, seule la mise au point donne sa vraie position : le reste repart de l'origine.
    let from = if level.auto && control != FOCUS {
        level.normal
    } else {
        level.value
    };
    match change {
        Change::By(share) => {
            let step = level.step.max(1);
            let raw = (share * (level.max - level.min) as f32 / step as f32).round() as i32;
            let raw = if raw == 0 { share.signum() as i32 } else { raw };
            ((from + raw * step).clamp(level.min, level.max), false)
        }
        Change::To(share) => (level.at(share), false),
        Change::Auto => (from, !level.auto),
        Change::Normal => (level.normal, level.can_auto),
    }
}
fn restore(device: &impl Device, kept: Option<Kept>) -> Result<(), String> {
    for (i, control) in [EXPOSURE, BRIGHTNESS].into_iter().enumerate() {
        let level = device.get(control)?;
        match kept {
            Some(kept) => put(device, control, kept[i].0, kept[i].1)?,
            None => normal(device, control, &level)?,
        }
    }
    Ok(())
}
/// Exécute un ordre. `kept` garde de quoi rendre l'image après une image noire.
pub fn apply(device: &impl Device, kept: &mut Option<Kept>, order: &Order) -> Result<(), String> {
    let missing = |_| {
        tr(
            "Réglage absent sur cette caméra",
            "This camera has no such setting",
        )
        .to_owned()
    };
    match order {
        Order::Lens(want) => {
            let zoom = device.get(ZOOM).map_err(missing)?;
            let tele = want.unwrap_or(!is_tele(&zoom));
            device.set(ZOOM, if tele { zoom.max } else { zoom.min }, false)
        }
        Order::Adjust(control, change) => {
            let level = device.get(*control).map_err(missing)?;
            // Toucher à ces deux réglages rallumerait l'image sans le dire.
            if [EXPOSURE, BRIGHTNESS].contains(control)
                && is_dark(&device.get(EXPOSURE)?, &device.get(BRIGHTNESS)?)
            {
                return Err(tr("Image noire en cours", "The image is black").into());
            }
            if *change == Change::Auto && !level.can_auto {
                return Err(tr("Pas d'automatique ici", "No automatic mode here").into());
            }
            let (value, auto) = target(*control, &level, *change);
            put(device, *control, value, auto)
        }
        Order::Light(order) => {
            let rgb = match order {
                Light::Set(rgb) => *rgb,
                Light::Toggle(rgb) if device.color()? == [0; 3] => *rgb,
                Light::Toggle(_) => [0; 3],
                Light::Cycle(list) => {
                    let now = device.color()?;
                    let next = list.iter().position(|c| *c == now).map_or(0, |i| i + 1);
                    let next = list.get(next).or(list.first());
                    *next.ok_or(tr("Aucune couleur choisie", "No colour chosen"))?
                }
            };
            device.set_color(rgb)
        }
        Order::Cut(want) => {
            let exposure = device.get(EXPOSURE).map_err(missing)?;
            let brightness = device.get(BRIGHTNESS).map_err(missing)?;
            let dark = is_dark(&exposure, &brightness);
            let want = want.unwrap_or(!dark);
            if want == dark {
                return Ok(());
            }
            if !want {
                return restore(device, kept.take());
            }
            // Un réglage déjà au plus bas ne serait pas une image à rendre.
            let keep = |l: &Level| {
                if !l.auto && l.value == l.min {
                    (l.normal, l.can_auto)
                } else {
                    (if l.auto { l.normal } else { l.value }, l.auto)
                }
            };
            let before = [keep(&exposure), keep(&brightness)];
            *kept = Some(before);
            let done = device
                .set(EXPOSURE, exposure.min, false)
                .and_then(|()| device.set(BRIGHTNESS, brightness.min, false))
                .and_then(|()| {
                    // La touche n'annonce une image noire que si la caméra le confirme.
                    if is_dark(&device.get(EXPOSURE)?, &device.get(BRIGHTNESS)?) {
                        Ok(())
                    } else {
                        Err(tr("La caméra a refusé", "The camera refused").into())
                    }
                });
            if done.is_err() {
                *kept = None;
                let _ = restore(device, Some(before));
            }
            done
        }
        Order::Reset => {
            *kept = None;
            let mut done = Err(tr("Aucun réglage", "No setting").to_owned());
            for (_, control) in SETTINGS {
                if let Ok(level) = device.get(control) {
                    normal(device, control, &level)?;
                    done = Ok(());
                }
            }
            done
        }
    }
}

/// L'image d'avant survit à un redémarrage de NovyDeck pendant une image noire.
fn file() -> Option<PathBuf> {
    let root = PathBuf::from(std::env::var_os("APPDATA")?);
    Some(root.join("NovyDeck/plugins/com.novydeck.emeet/before.json"))
}
fn parse(value: &Value) -> Option<Kept> {
    let one = |i: usize| {
        let value = &value[i];
        Some((value[0].as_i64()?.try_into().ok()?, value[1].as_bool()?))
    };
    Some([one(0)?, one(1)?])
}
fn load() -> Option<Kept> {
    parse(&serde_json::from_slice(&std::fs::read(file()?).ok()?).ok()?)
}
fn save(kept: Option<Kept>) {
    let Some(file) = file() else { return };
    match kept {
        Some(kept) => {
            let _ = file.parent().map(std::fs::create_dir_all);
            let _ = std::fs::write(file, json!(kept).to_string());
        }
        None => {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// Fil de la caméra : ordres au fil de l'eau, relecture régulière tant qu'une touche est visible.
pub fn run(asks: Receiver<Ask>, tell: Sender<Tell>) {
    camera::start();
    let (mut camera, mut kept) = (None::<Camera>, load());
    let (mut watched, mut lit) = (BTreeSet::new(), false);
    let mut shown = None::<View>;
    let (mut seen, mut seen_light) = (None::<Instant>, None::<Instant>);
    let mut turned = None::<Instant>;
    loop {
        let idle = watched.is_empty() && !lit;
        let wait = if idle {
            Duration::from_secs(3600)
        } else {
            seen.map_or(Duration::ZERO, |at| LOOK.saturating_sub(at.elapsed()))
        };
        match asks.recv_timeout(wait) {
            Ok(Ask::Watch(controls, light)) => {
                (watched, lit) = (controls, light);
                (seen, seen_light, shown) = (None, None, None);
                // Plus rien à montrer : la caméra est rendue à Windows.
                if watched.is_empty() && !lit {
                    camera = None;
                }
                continue;
            }
            Ok(Ask::Do(context, order)) => {
                if camera.is_none() {
                    camera = Camera::find().ok().flatten();
                }
                let before = kept;
                let done = match &camera {
                    Some(camera) => {
                        let echo = Echo {
                            camera,
                            view: RefCell::new(shown.clone().unwrap_or_default()),
                            turning: turned.is_some_and(|at| at.elapsed() < TURN),
                        };
                        let done = apply(&echo, &mut kept, &order);
                        let mut view = echo.view.into_inner();
                        view.name = Some(camera.name.clone());
                        if shown.as_ref() != Some(&view) {
                            shown = Some(view.clone());
                            if tell.send(Tell::View(view)).is_err() {
                                return;
                            }
                        }
                        done
                    }
                    None => Err(tr("Caméra débranchée", "Camera unplugged").into()),
                };
                if kept != before {
                    save(kept);
                }
                if matches!(order, Order::Lens(_)) {
                    turned = Some(Instant::now());
                }
                // La relecture confirme, une fois la caméra calmée.
                seen = Some(Instant::now());
                seen_light = seen;
                if tell.send(Tell::Done(context, done)).is_err() {
                    return;
                }
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        seen = Some(Instant::now());
        // Une caméra rebranchée doit être cherchée à nouveau : l'ancienne ne répond plus.
        if camera.as_ref().is_some_and(|c| c.get(BRIGHTNESS).is_err()) {
            camera = None;
        }
        if camera.is_none() {
            camera = Camera::find().ok().flatten();
            seen_light = None;
        }
        let mut view = View::default();
        if let Some(camera) = &camera {
            view.name = Some(camera.name.clone());
            for control in &watched {
                if let Ok(level) = camera.get(*control) {
                    view.levels.insert(*control, level);
                }
            }
            view.light = shown.as_ref().and_then(|v| v.light);
            if lit && seen_light.is_none_or(|at| at.elapsed() >= LOOK_LIGHT) {
                seen_light = Some(Instant::now());
                view.light = light::color(&camera.path).ok();
            }
        }
        if shown.as_ref() != Some(&view) {
            shown = Some(view.clone());
            if tell.send(Tell::View(view)).is_err() {
                return;
            }
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::camera::{SHARPNESS, WHITE_BALANCE};
    use std::cell::Cell;

    pub struct Fake {
        levels: RefCell<HashMap<Control, Level>>,
        light: Cell<Rgb>,
        /// La caméra accepte l'ordre mais n'en fait rien.
        deaf: Cell<Option<Control>>,
    }
    impl Fake {
        fn new() -> Self {
            let level = |min, max, step, normal, can_auto| Level {
                value: normal,
                min,
                max,
                step,
                normal,
                auto: can_auto,
                can_auto,
            };
            Self {
                levels: RefCell::new(HashMap::from([
                    (BRIGHTNESS, level(0, 255, 1, 128, false)),
                    (EXPOSURE, level(-13, -1, 1, -5, true)),
                    (WHITE_BALANCE, level(2300, 7500, 1, 5000, true)),
                    (ZOOM, level(0, 400, 1, 0, false)),
                ])),
                light: Cell::new([0, 221, 255]),
                deaf: Cell::new(None),
            }
        }
        fn read(&self, control: Control) -> (i32, bool) {
            let level = self.levels.borrow()[&control];
            (level.value, level.auto)
        }
    }
    impl Device for Fake {
        fn get(&self, control: Control) -> Result<Level, String> {
            self.levels
                .borrow()
                .get(&control)
                .copied()
                .ok_or("absent".into())
        }
        fn set(&self, control: Control, value: i32, auto: bool) -> Result<(), String> {
            if self.deaf.get() == Some(control) {
                return Ok(());
            }
            let mut levels = self.levels.borrow_mut();
            let level = levels.get_mut(&control).ok_or("absent")?;
            assert!(
                (level.min..=level.max).contains(&value),
                "{control:?} {value}"
            );
            // Comme la vraie : en automatique, la valeur reçue est ignorée.
            if !auto {
                level.value = value;
            }
            level.auto = auto;
            Ok(())
        }
        fn color(&self) -> Result<Rgb, String> {
            Ok(self.light.get())
        }
        fn set_color(&self, rgb: Rgb) -> Result<(), String> {
            self.light.set(rgb);
            Ok(())
        }
    }
    #[test]
    fn the_lens_goes_from_one_end_to_the_other() {
        let (camera, mut kept) = (Fake::new(), None);
        for (order, zoom) in [
            (None, 400),
            (None, 0),
            (Some(true), 400),
            (Some(true), 400),
            (Some(false), 0),
        ] {
            apply(&camera, &mut kept, &Order::Lens(order)).unwrap();
            assert_eq!(camera.read(ZOOM).0, zoom);
        }
    }
    #[test]
    fn a_step_stays_inside_the_bounds_and_always_moves() {
        let (camera, mut kept) = (Fake::new(), None);
        let mut turn = |control, change| apply(&camera, &mut kept, &Order::Adjust(control, change));
        turn(BRIGHTNESS, Change::By(0.1)).unwrap();
        assert_eq!(camera.read(BRIGHTNESS), (154, false));
        turn(BRIGHTNESS, Change::By(1.0)).unwrap();
        assert_eq!(camera.read(BRIGHTNESS), (255, false));
        // 1 % de l'exposition est moins qu'un cran : un cran quand même, et on quitte l'automatique.
        turn(EXPOSURE, Change::By(-0.01)).unwrap();
        assert_eq!(camera.read(EXPOSURE), (-6, false));
        turn(EXPOSURE, Change::Auto).unwrap();
        assert!(camera.read(EXPOSURE).1);
        turn(WHITE_BALANCE, Change::To(0.0)).unwrap();
        assert_eq!(camera.read(WHITE_BALANCE), (2300, false));
        turn(WHITE_BALANCE, Change::Normal).unwrap();
        assert_eq!(camera.read(WHITE_BALANCE), (5000, true));
        assert!(turn(BRIGHTNESS, Change::Auto).is_err());
        assert!(turn(SHARPNESS, Change::By(0.1)).is_err());
    }
    #[test]
    fn a_black_image_gives_back_exactly_what_was_there() {
        let (camera, mut kept) = (Fake::new(), None);
        camera.set(BRIGHTNESS, 90, false).unwrap();
        apply(&camera, &mut kept, &Order::Cut(None)).unwrap();
        assert_eq!(camera.read(EXPOSURE), (-13, false));
        assert_eq!(camera.read(BRIGHTNESS), (0, false));
        // Demander deux fois le noir ne perd pas l'image d'avant.
        apply(&camera, &mut kept, &Order::Cut(Some(true))).unwrap();
        assert!(apply(
            &camera,
            &mut kept,
            &Order::Adjust(BRIGHTNESS, Change::By(0.1))
        )
        .is_err());
        assert_eq!(parse(&json!(kept.unwrap())), kept);
        apply(&camera, &mut kept, &Order::Cut(None)).unwrap();
        assert_eq!(camera.read(EXPOSURE), (-5, true));
        assert_eq!(camera.read(BRIGHTNESS), (90, false));
        // Sans mémoire (nouveau PC, fichier perdu), l'image d'origine revient.
        apply(&camera, &mut kept, &Order::Cut(Some(true))).unwrap();
        apply(&camera, &mut None, &Order::Cut(Some(false))).unwrap();
        assert_eq!(camera.read(BRIGHTNESS), (128, false));
    }
    #[test]
    fn a_refused_black_image_is_never_announced() {
        let (camera, mut kept) = (Fake::new(), None);
        camera.deaf.set(Some(EXPOSURE));
        assert!(apply(&camera, &mut kept, &Order::Cut(Some(true))).is_err());
        assert_eq!(kept, None);
        assert_eq!(camera.read(BRIGHTNESS), (128, false));
    }
    #[test]
    fn colours_turn_in_order_and_go_dark() {
        let (camera, mut kept) = (Fake::new(), None);
        let (cyan, pink) = ([0, 221, 255], [255, 40, 150]);
        let mut paint = |light| apply(&camera, &mut kept, &Order::Light(light));
        paint(Light::Cycle(vec![cyan, pink])).unwrap();
        assert_eq!(camera.light.get(), pink);
        paint(Light::Cycle(vec![cyan, pink])).unwrap();
        assert_eq!(camera.light.get(), cyan);
        paint(Light::Toggle(pink)).unwrap();
        assert_eq!(camera.light.get(), [0; 3]);
        paint(Light::Toggle(pink)).unwrap();
        assert_eq!(camera.light.get(), pink);
        assert!(paint(Light::Cycle(vec![])).is_err());
    }
    #[test]
    fn reset_leaves_the_lens_alone() {
        let (camera, mut kept) = (Fake::new(), Some([(-5, true), (90, false)]));
        camera.set(ZOOM, 400, false).unwrap();
        camera.set(EXPOSURE, -9, false).unwrap();
        apply(&camera, &mut kept, &Order::Reset).unwrap();
        assert_eq!(camera.read(EXPOSURE), (-5, true));
        assert_eq!((camera.read(ZOOM).0, kept), (400, None));
    }
    /// Passe par chaque touche sur la vraie caméra, relit, puis remet tout comme avant.
    #[test]
    #[ignore = "vraie caméra EMEET"]
    fn live_every_order_then_restore() {
        camera::start();
        let start = Instant::now();
        let camera = Camera::find().unwrap().expect("caméra EMEET branchée");
        let camera = Echo {
            camera: &camera,
            view: RefCell::default(),
            turning: false,
        };
        println!("trouvée en {:?}", start.elapsed());
        let wait = || std::thread::sleep(Duration::from_millis(700));
        let mut kept = None;
        let read = |c| camera.get(c).map(|l| (l.value, l.auto)).unwrap();
        let zoom = camera.get(ZOOM).unwrap();
        let color = camera.color().unwrap();
        for _ in 0..2 {
            apply(&camera, &mut kept, &Order::Lens(None)).unwrap();
            wait();
            println!("objectif : zoom {}", read(ZOOM).0);
        }
        for (name, control) in SETTINGS {
            let before = camera.get(control).unwrap();
            for change in [Change::By(0.1), Change::By(-0.2)] {
                apply(&camera, &mut kept, &Order::Adjust(control, change)).unwrap();
                wait();
                println!("{name} {change:?} : {:?}", read(control));
            }
            apply(&camera, &mut kept, &Order::Adjust(control, Change::Normal)).unwrap();
            wait();
            println!(
                "{name} origine : {:?} (avant {:?})",
                read(control),
                (before.value, before.auto)
            );
        }
        for light in [
            Light::Set([255, 40, 150]),
            Light::Toggle(color),
            Light::Toggle(color),
        ] {
            apply(&camera, &mut kept, &Order::Light(light.clone())).unwrap();
            wait();
            println!("{light:?} : {:?}", camera.color());
        }
        for _ in 0..2 {
            apply(&camera, &mut kept, &Order::Cut(None)).unwrap();
            wait();
            println!(
                "coupure : exposition {:?} luminosité {:?}",
                read(EXPOSURE),
                read(BRIGHTNESS)
            );
        }
        camera.set(ZOOM, zoom.value, false).unwrap();
        camera.set_color(color).unwrap();
    }
    #[test]
    #[ignore = "vraie caméra EMEET"]
    fn live_speed() {
        camera::start();
        let camera = Camera::find().unwrap().unwrap();
        for control in [BRIGHTNESS, EXPOSURE, WHITE_BALANCE, ZOOM] {
            let t = Instant::now();
            let old = camera.get(control).unwrap();
            let read = t.elapsed();
            let t = Instant::now();
            camera.set(control, old.value, old.auto).unwrap();
            println!("{control:?} lecture {read:?} écriture {:?}", t.elapsed());
        }
        let t = Instant::now();
        let color = light::color(&camera.path);
        println!("voyant lecture {:?} {color:?}", t.elapsed());
        for zoom in [400, 0] {
            camera.set(ZOOM, zoom, false).unwrap();
            let t = Instant::now();
            let mut last = -1;
            while t.elapsed() < Duration::from_secs(3) {
                let now = camera.get(ZOOM).unwrap().value;
                if now != last {
                    println!("zoom {zoom} : lu {now} à {:?}", t.elapsed());
                    last = now;
                }
            }
        }
    }
}
