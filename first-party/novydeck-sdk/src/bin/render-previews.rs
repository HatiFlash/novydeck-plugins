//! Dessine les touches des plugins, image par image, avec le code des plugins eux-mêmes.
//! Usage : render-previews [dossier] ; une image fixe par touche, plus la suite de chaque animation.
use novydeck_sdk::{
    face::{command, command_icon, ease_in_out, Face, Glyph, Motion, PRESS},
    faces::{self, glyphs, tints, Sky, Turn, Voice},
    icon::{self, PLAY},
    tr,
};
use std::{fs, path::PathBuf};

/// Vingt images par seconde, comme sur le deck.
const RATE: f32 = 20.0;
/// Animation d'une icône, puis un court repos.
const ICON: f32 = 1.6;
fn play(t: f32) -> f32 {
    (t / PLAY.as_secs_f32()).min(1.0)
}
struct Out(PathBuf);
impl Out {
    /// Une animation de `seconds`, et son image de référence prise à l'instant `rest`.
    fn film(
        &self,
        name: &str,
        seconds: f32,
        rest: f32,
        draw: impl Fn(f32) -> Face,
    ) -> Result<(), String> {
        let folder = self.0.join(name);
        fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        for i in 0..(seconds * RATE).round() as usize {
            let png = draw(i as f32 / RATE).png()?;
            fs::write(folder.join(format!("{i:03}.png")), png).map_err(|e| e.to_string())?;
        }
        fs::write(self.0.join(format!("{name}.png")), draw(rest).png()?).map_err(|e| e.to_string())
    }
}
fn main() -> Result<(), String> {
    let root = std::env::args().nth(1).map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../previews"),
        PathBuf::from,
    );
    let out = Out(root);
    let ms = |t: f32| ((t.fract() * 1000.0) as u32, t as u32);
    out.film("clock", 4.0, 3.5, |t| {
        let (ms, s) = ms(t);
        faces::clock("20:47", &format!("{:02}", 34 + s), faces::beat(34 + s, ms))
    })?;
    out.film("clock-date", 4.0, 3.5, |t| {
        let (ms, s) = ms(t);
        faces::clock("20:47", "23/12/2026", faces::beat(34 + s, ms))
    })?;
    out.film("timer", 4.0, 3.5, |t| {
        let (ms, s) = ms(t);
        let left = 205 - s;
        let ring = (left as f32 + 1.0 - faces::beat(1, ms) * 60.0) / 300.0;
        faces::duration(
            &format!("{:02}:{:02}", left / 60, left % 60),
            ring,
            true,
            true,
            t / 0.4,
        )
    })?;
    out.film("timer-end", 4.0, 0.1, |t| {
        let (ms, s) = ms(t);
        let left = 9 - s;
        let ring = (left as f32 + 1.0 - faces::beat(1, ms) * 60.0) / 60.0;
        faces::duration(&format!("00:{left:02}"), ring, true, true, 1.0)
    })?;
    out.film("alarm", 4.0, 0.25, |t| {
        faces::alarm(tr("C'est fini !", "Time's up!"), t)
    })?;
    out.film("stopwatch", 4.0, 3.5, |t| {
        let (ms, s) = ms(t);
        faces::duration(
            &format!("01:{:02}", 38 + s),
            faces::beat(38 + s, ms),
            true,
            false,
            t / 0.4,
        )
    })?;
    out.film("stopwatch-paused", 1.0, 0.9, |t| {
        faces::duration("01:42", 0.7, false, false, t / 0.4)
    })?;
    out.film("counter", 1.0, 0.95, |t| {
        faces::count(41, 42, tr("Compteur", "Count"), t / 0.6)
    })?;
    out.film("counter-reset", 1.0, 0.95, |t| {
        faces::count(42, 0, tr("Compteur", "Count"), t / 0.6)
    })?;
    let press = |t: f32| (t < 0.9).then_some((t / 0.9, true));
    out.film("note", 1.2, 1.1, |t| {
        faces::note(
            glyphs::NOTES,
            tr(
                "Bonjour, je reviens vers vous demain",
                "Hello, I will get back to you tomorrow",
            ),
            tr("Vide", "Empty"),
            press(t),
        )
    })?;
    out.film("clipboard", 1.2, 1.1, |t| {
        faces::note(
            glyphs::COPY,
            "https://github.com/HatiFlash/NovyDeck",
            tr("Vide", "Empty"),
            press(t),
        )
    })?;
    out.film("clipboard-empty", 0.1, 0.0, |_| {
        faces::note(glyphs::COPY, "", tr("Vide", "Empty"), None)
    })?;
    // Courbes d'exemple : douces, bornées, jamais présentées comme une mesure.
    let curve = |seed: f32, base: f32, wide: f32| {
        move |t: f32| -> Vec<f32> {
            (0..24)
                .map(|i| {
                    let x = i as f32 + t * 0.8;
                    base + wide
                        * ((x * 0.55 + seed).sin() * 0.6 + (x * 1.23 + seed * 2.0).sin() * 0.4)
                })
                .collect()
        }
    };
    for (name, tint, label, detail, curve) in [
        ("cpu", tints::MONITOR, "CPU", "", curve(1.0, 0.34, 0.16)),
        (
            "ram",
            tints::RAM,
            "RAM",
            tr("20,1 Go", "20.1 GB"),
            curve(2.0, 0.63, 0.02),
        ),
        ("gpu", tints::GPU, "GPU", "", curve(4.0, 0.56, 0.22)),
    ] {
        out.film(name, 6.0, 2.0, |t| {
            let history = curve(t);
            faces::gauge(tint, label, history.last().copied(), detail, &history)
        })?;
    }
    out.film("gpu-hot", 0.1, 0.0, |_| {
        faces::gauge(
            tints::GPU,
            "GPU",
            Some(0.97),
            "",
            &curve(3.0, 0.86, 0.12)(0.0),
        )
    })?;
    out.film("temperature", 6.0, 2.0, |t| {
        faces::temperatures([
            ("CPU", Some(58.0 + 5.0 * (t * 0.8).sin())),
            ("GPU", Some(67.0 + 4.0 * (t * 0.6).cos())),
        ])
    })?;
    // Pochette dessinée ici : aucune œuvre réelle n'est reproduite.
    let cover = |a: [u8; 3], b: [u8; 3]| {
        image::RgbaImage::from_fn(144, 144, |x, y| {
            let (x, y) = (x as f32, y as f32);
            let d = (x - 72.0).hypot(y - 58.0);
            let sky = novydeck_sdk::face::mix(a, b, y / 144.0);
            let c = if d < 34.0 && (y < 58.0 || (y as u32 / 5) % 2 == 0) {
                [255, 224, 150]
            } else {
                sky
            };
            image::Rgba([c[0], c[1], c[2], 255])
        })
    };
    let (one, two) = (
        cover([250, 96, 130], [66, 30, 120]),
        cover([60, 200, 210], [24, 40, 110]),
    );
    let song = |playing| faces::Track {
        cover: Some(&one),
        before: None,
        title: tr("Route de nuit", "Night drive"),
        artist: tr("Exemple", "Example"),
        playing,
        progress: Some(0.42),
    };
    out.film("nowplaying", 4.0, 0.6, |t| {
        faces::track(&song(true), t, 1.0)
    })?;
    out.film("nowplaying-paused", 0.6, 0.55, |t| {
        faces::track(&song(false), t, t / 0.5)
    })?;
    out.film("nowplaying-change", 1.6, 1.5, |t| {
        let next = faces::Track {
            cover: Some(&two),
            before: Some((&one, t / 0.6)),
            title: tr("Marée haute", "High tide"),
            progress: Some(0.02),
            ..song(true)
        };
        faces::track(&next, t, 1.0)
    })?;
    for (name, tint, glyph, motion) in [
        ("next", tints::MEDIA, glyphs::NEXT, Motion::Right),
        ("previous", tints::MEDIA, glyphs::PREVIOUS, Motion::Left),
        ("wallpaper", tints::WALLPAPER, glyphs::PICTURE, Motion::Pop),
        (
            "wallpaper-playlist",
            tints::WALLPAPER,
            glyphs::MUSIC,
            Motion::Pop,
        ),
        (
            "wallpaper-next",
            tints::WALLPAPER,
            glyphs::NEXT,
            Motion::Right,
        ),
        (
            "wallpaper-profile",
            tints::WALLPAPER,
            glyphs::USER,
            Motion::Pop,
        ),
        (
            "wallpaper-pause",
            tints::WALLPAPER,
            glyphs::PAUSE,
            Motion::Pop,
        ),
        (
            "wallpaper-play",
            tints::WALLPAPER,
            glyphs::PLAY,
            Motion::Pop,
        ),
        (
            "wallpaper-stop",
            tints::WALLPAPER,
            glyphs::STOP,
            Motion::Pop,
        ),
        (
            "wallpaper-mute",
            tints::WALLPAPER,
            glyphs::MUTE,
            Motion::Swing,
        ),
        (
            "wallpaper-unmute",
            tints::WALLPAPER,
            glyphs::UNMUTE,
            Motion::Swing,
        ),
    ] {
        let glyph = Glyph::png(glyph);
        out.film(name, 1.2, 1.1, |t| {
            command(
                tint,
                &glyph,
                motion,
                (t < 0.9).then_some((t / 0.9, Some(true))),
            )
        })?;
    }
    out.film("saver-off", 0.1, 0.0, |_| faces::saver(0.0, 0.0))?;
    out.film("saver-to-night", 1.4, 1.35, |t| faces::saver(t / 1.3, 0.0))?;
    out.film("saver-on", faces::NIGHT_LOOP, 0.9, |t| faces::saver(1.0, t))?;
    out.film("osd-on", 1.0, 0.95, |t| {
        faces::osd(Some(true), "OSD ON", t / 0.7)
    })?;
    out.film("osd-off", 1.0, 0.95, |t| {
        faces::osd(Some(false), "OSD OFF", t / 0.7)
    })?;
    out.film("osd-unknown", 0.1, 0.0, |_| faces::osd(None, "OSD ?", 1.0))?;
    out.film("lights-on", 1.6, 1.55, |t| {
        faces::lights(
            (t / 0.4).min(1.0),
            novydeck_sdk::face::ease_out(t / 1.4),
            tr("Allumer", "Lights on"),
        )
    })?;
    out.film("lights-off", 1.0, 0.95, |t| {
        faces::lights(1.0 - (t / 0.6).min(1.0), 0.0, tr("Éteindre", "Lights off"))
    })?;
    // Affluence d'exemple, jamais présentée comme une mesure.
    let crowd: Vec<f32> = (0..24)
        .map(|i| 90.0 + i as f32 * 1.6 + 9.0 * (i as f32 * 0.7).sin())
        .collect();
    out.film("viewers", 0.9, 0.85, |t| {
        let count = 121 + (7.0 * novydeck_sdk::face::ease_in_out(t / 0.7)) as u32;
        faces::viewers(Some(&count.to_string()), &crowd, t / 0.8)
    })?;
    out.film("videos", 1.2, 1.15, |t| {
        faces::videos("3", "NovyDeck", ease_in_out((t / 0.35).min(1.0)))
    })?;
    out.film("videos-none", 0.1, 0.0, |_| {
        faces::videos("0", "NovyDeck", 0.0)
    })?;
    out.film("videos-off", 0.1, 0.0, |_| {
        faces::videos_off(tr("Chaîne à choisir", "Pick a channel"))
    })?;
    out.film("viewers-off", 0.1, 0.0, |_| {
        faces::viewers_off(tr("Pas de direct", "Not live"))
    })?;
    let hello = tr("Merci d'être là !", "Thanks for being here!");
    out.film("chat", 0.1, 0.0, |_| faces::chat(hello, Voice::Rest))?;
    out.film("chat-links", 0.1, 0.0, |_| {
        let text = tr("Le Discord est en description", "Discord link is below");
        faces::chat(text, Voice::Rest)
    })?;
    out.film("chat-send", 2.6, 0.55, |t| {
        let state = if t < 1.2 {
            Voice::Sending(t)
        } else {
            Voice::Done((t - 1.2) / 1.3, true)
        };
        faces::chat(hello, state)
    })?;
    out.film("assistant", 0.1, 0.0, |_| {
        faces::assistant(tr("Allume le salon", "Turn on the lounge"), Voice::Rest)
    })?;
    out.film("assistant-send", 2.8, 0.55, |t| {
        let state = if t < 1.6 {
            Voice::Sending(t)
        } else {
            Voice::Done((t - 1.6) / 1.1, true)
        };
        faces::assistant(tr("Allume le salon", "Turn on the lounge"), state)
    })?;
    let reading = |name: &str, value: &str, unit: &str, lit| faces::Reading {
        name: name.into(),
        value: value.into(),
        unit: unit.into(),
        lit,
    };
    let salon = tr("Température du salon", "Living room temperature");
    let warm = |v| reading(salon, v, "°C", None);
    let (before, after) = (warm(tr("21,3", "21.3")), warm(tr("21,5", "21.5")));
    out.film("state-sensor", 0.6, 0.6, |t| {
        faces::reading(Some(&before), &after, (t / 0.45).min(1.0))
    })?;
    let lamp = tr("Lampe du salon", "Living room lamp");
    let (off, on) = (
        reading(lamp, tr("Éteint", "Off"), "", Some(false)),
        reading(lamp, tr("Allumé", "On"), "", Some(true)),
    );
    out.film("state-on", 0.6, 0.6, |t| {
        faces::reading(Some(&off), &on, (t / 0.45).min(1.0))
    })?;
    out.film("state-off", 0.6, 0.6, |t| {
        faces::reading(Some(&on), &off, (t / 0.45).min(1.0))
    })?;
    let battery = tr("Batterie du téléphone", "Phone battery");
    let (low, high) = (
        reading(battery, "64", "%", None),
        reading(battery, "82", "%", None),
    );
    out.film("state-level", 0.6, 0.6, |t| {
        faces::reading(Some(&low), &high, (t / 0.45).min(1.0))
    })?;
    out.film("house-on", 1.2, 1.1, |t| {
        faces::house(
            Some((t / 0.4).min(1.0)),
            Some(((t / 0.9).min(1.0), Some(true))),
        )
    })?;
    out.film("house-off", 1.2, 1.1, |t| {
        faces::house(
            Some(1.0 - (t / 0.4).min(1.0)),
            Some(((t / 0.9).min(1.0), Some(true))),
        )
    })?;
    out.film("house-unknown", 0.1, 0.0, |_| faces::house(None, None))?;
    out.film("house-busy", 2.0, 0.6, |t| faces::house_busy(Some(0.0), t))?;
    for (name, sky, value, small) in [
        ("weather-sun", Sky::ClearDay, "24°", "Paris"),
        ("weather-night", Sky::ClearNight, "11°", "Paris"),
        ("weather-partly", Sky::PartlyDay, "19°", "Lyon"),
        ("weather-partly-night", Sky::PartlyNight, "9°", "Lyon"),
        ("weather-cloudy", Sky::Cloudy, "15°", "Lille"),
        ("weather-fog", Sky::Fog, "6°", "Nantes"),
        ("weather-rain", Sky::Rain, "12°", "Brest"),
        ("weather-snow", Sky::Snow, "-2°", "Grenoble"),
        ("weather-storm", Sky::Storm, "21°", "Toulouse"),
        (
            "weather-forecast",
            Sky::Rain,
            "8° / 14°",
            tr("Demain", "Tomorrow"),
        ),
        (
            "weather-offline",
            Sky::Offline,
            "—",
            tr("Hors ligne", "Offline"),
        ),
    ] {
        out.film(name, 5.2, 0.05, |t| faces::weather(sky, value, small, t))?;
    }
    for (name, label, live) in [
        ("activity", tr("Actif", "Active"), true),
        ("activity-game", tr("En jeu", "Gaming"), true),
        ("activity-away", tr("Au repos", "Away"), false),
    ] {
        out.film(name, 1.4, 1.35, |t| faces::activity(label, live, t / 1.2))?;
    }
    for (name, phrase) in [
        ("assistant-music", tr("Mets du jazz", "Play some jazz")),
        (
            "assistant-heat",
            tr("Chauffe à 20 degrés", "Heat to 20 degrees"),
        ),
    ] {
        out.film(name, 0.1, 0.0, |_| faces::assistant(phrase, Voice::Rest))?;
    }
    let half = |t: f32| (t / 0.5).min(1.0);
    let (wide, tele) = (tr("Grand angle", "Wide"), tr("Téléobjectif", "Telephoto"));
    out.film("camera-lens", 1.4, 0.0, |t| {
        faces::lenses(
            ease_in_out(t / 0.5),
            if t > 0.25 { tele } else { wide },
            play(t),
        )
    })?;
    out.film("camera-tele", 0.1, 0.0, |_| faces::lenses(1.0, tele, 1.0))?;
    for (name, icon, label, value, share, auto, turn) in [
        (
            "camera-brighter",
            &icon::BRIGHTNESS,
            tr("Luminosité", "Brightness"),
            "60 %",
            0.6,
            false,
            Turn::Up,
        ),
        (
            "camera-darker",
            &icon::BRIGHTNESS,
            tr("Luminosité", "Brightness"),
            "40 %",
            0.4,
            false,
            Turn::Down,
        ),
        (
            "camera-saturation",
            &icon::SATURATION,
            "Saturation",
            "55 %",
            0.55,
            false,
            Turn::Up,
        ),
        (
            "camera-warmth",
            &icon::THERMOMETER,
            tr("Bal. des blancs", "White balance"),
            "5000 K",
            0.52,
            false,
            Turn::Up,
        ),
        (
            "camera-auto",
            &icon::SHUTTER,
            tr("Exposition", "Exposure"),
            "Auto",
            0.67,
            true,
            Turn::Fixed,
        ),
        (
            "camera-focus",
            &icon::FOCUS,
            tr("Mise au point", "Focus"),
            "Auto",
            0.4,
            true,
            Turn::Fixed,
        ),
    ] {
        out.film(name, ICON, 0.0, |t| {
            let look = (tints::CAMERA, icon, play(t));
            faces::dial(look, label, value, share, auto, turn)
        })?;
    }
    out.film("camera-light", ICON, 0.0, |t| {
        faces::camera_light([0, 221, 255], tr("Voyant", "Light"), play(t))
    })?;
    out.film("camera-light-pink", ICON, 0.0, |t| {
        faces::camera_light([255, 40, 150], tr("Voyant", "Light"), play(t))
    })?;
    out.film("camera-light-off", ICON, 0.0, |t| {
        faces::camera_light([0; 3], tr("Éteint", "Off"), play(t))
    })?;
    out.film("camera-cut", 1.4, 0.0, |t| {
        faces::cut(
            (tints::CAMERA, &icon::WEBCAM, play(t)),
            ease_in_out(half(t)),
            if t > 0.25 {
                tr("Image noire", "Black image")
            } else {
                tr("À l'image", "On camera")
            },
        )
    })?;
    out.film("camera-black", 0.1, 0.0, |_| {
        faces::cut(
            (tints::CAMERA, &icon::WEBCAM, 1.0),
            1.0,
            tr("Image noire", "Black image"),
        )
    })?;
    let press = |t: f32| (0.0 < t && t < PRESS.as_secs_f32()).then(|| (t / 0.9, Some(true)));
    out.film("camera-reset", ICON, 0.0, |t| {
        command_icon(tints::CAMERA, &icon::UNDO, play(t), press(t))
    })?;
    out.film("camera-off", 0.1, 0.0, |_| {
        faces::absent(
            (tints::CAMERA, &icon::WEBCAM, 1.0),
            tr("Caméra débranchée", "Camera unplugged"),
        )
    })?;
    for (name, icon, label) in [
        (
            "nvidia-noise",
            &icon::MICROPHONE,
            tr("Bruit du micro", "Mic noise"),
        ),
        (
            "nvidia-echo",
            &icon::SOUNDWAVE,
            tr("Écho du micro", "Mic echo"),
        ),
        (
            "nvidia-voice",
            &icon::SPEAK,
            tr("Voix studio", "Studio voice"),
        ),
        (
            "nvidia-others",
            &icon::HEADSET,
            tr("Bruit des autres", "Others' noise"),
        ),
        (
            "nvidia-speaker",
            &icon::SPEAKER,
            tr("Écho des autres", "Others' echo"),
        ),
        ("nvidia-blur", &icon::PERSON, tr("Fond flou", "Blur")),
        (
            "nvidia-remove",
            &icon::ERASER,
            tr("Fond retiré", "No backdrop"),
        ),
        (
            "nvidia-replace",
            &icon::PICTURE,
            tr("Fond remplacé", "New backdrop"),
        ),
        (
            "nvidia-frame",
            &icon::FOCUS,
            tr("Cadrage auto", "Auto frame"),
        ),
        (
            "nvidia-eyes",
            &icon::EYES,
            tr("Regard caméra", "Eye contact"),
        ),
        ("nvidia-key-light", &icon::SUN, tr("Éclairage", "Key light")),
        ("nvidia-vignette", &icon::AUTOFOCUS, "Vignette"),
        (
            "nvidia-video",
            &icon::WAND,
            tr("Bruit vidéo", "Video noise"),
        ),
        (
            "nvidia-film",
            &icon::FILM,
            tr("Images en plus", "More frames"),
        ),
    ] {
        out.film(name, ICON, 0.0, |t| {
            faces::switch((tints::NVIDIA, icon, play(t)), 1.0, label)
        })?;
    }
    let blur = tr("Fond flou", "Blur");
    let person = |t| (tints::NVIDIA, &icon::PERSON, play(t));
    out.film("nvidia-switch", 2.0, 0.0, |t| {
        let lit = ease_in_out(t / 0.26);
        faces::switch(
            (tints::NVIDIA, &icon::EYES, play(t)),
            lit,
            tr("Regard caméra", "Eye contact"),
        )
    })?;
    out.film("nvidia-more-blur", ICON, 0.0, |t| {
        faces::dial(person(t), blur, "60 %", 0.6, false, Turn::Up)
    })?;
    out.film("nvidia-less-blur", ICON, 0.0, |t| {
        faces::dial(person(t), blur, "40 %", 0.4, false, Turn::Down)
    })?;
    for (name, icon) in [
        ("nvidia-replay", &icon::REPLAY),
        ("nvidia-instant", &icon::HISTORY),
        ("nvidia-record", &icon::RECORD),
        ("nvidia-screenshot", &icon::SCREENSHOT),
        ("nvidia-overlay", &icon::LAYERS),
        ("nvidia-stats", &icon::STATS),
        ("nvidia-layout", &icon::DASHBOARD),
        ("nvidia-photo", &icon::SHUTTER),
        ("nvidia-filters", &icon::FILTER),
    ] {
        out.film(name, ICON, 0.0, |t| {
            command_icon(tints::NVIDIA, icon, play(t), press(t))
        })?;
    }
    // Euro Truck.
    for (name, icon) in [
        ("truck-lights", &icon::HEADLIGHT),
        ("truck-high", &icon::HIGHBEAM),
        ("truck-flash", &icon::HEADFLASH),
        ("truck-beacon", &icon::BEACON),
        ("truck-left", &icon::TURNLEFT),
        ("truck-right", &icon::TURNRIGHT),
        ("truck-hazard", &icon::HAZARD),
        ("truck-horn", &icon::HORN),
        ("truck-airhorn", &icon::AIRHORN),
        ("truck-engine", &icon::ENGINE),
        ("truck-ignition", &icon::BATTERY),
        ("truck-park", &icon::PARKBRAKE),
        ("truck-engine-brake", &icon::BRAKE),
        ("truck-more-brake", &icon::BRAKEUP),
        ("truck-less-brake", &icon::BRAKEDOWN),
        ("truck-cruise", &icon::CRUISE),
        ("truck-faster", &icon::CRUISEUP),
        ("truck-slower", &icon::CRUISEDOWN),
        ("truck-resume", &icon::CRUISEBACK),
        ("truck-up", &icon::GEARUP),
        ("truck-down", &icon::GEARDOWN),
        ("truck-wipers", &icon::WIPER),
        ("truck-trailer", &icon::TRAILER),
        ("truck-axle", &icon::AXLE),
        ("truck-diff", &icon::DIFFLOCK),
        ("truck-map", &icon::MAP),
        ("truck-confirm", &icon::CONFIRM),
        ("truck-mirrors", &icon::MIRROR),
        ("truck-radio", &icon::RADIO),
    ] {
        out.film(name, ICON, 0.0, |t| {
            command_icon(tints::ROAD, icon, play(t), press(t))
        })?;
    }
    // Discord.
    let discord = |icon, t| (tints::DISCORD, icon, play(t));
    let (open, muted) = (tr("Micro ouvert", "Mic on"), tr("Micro coupé", "Muted"));
    out.film("discord-mute", 1.6, 0.0, |t| {
        let label = if t > 0.14 { muted } else { open };
        faces::cut(discord(&icon::MICROPHONE, t), ease_in_out(t / 0.28), label)
    })?;
    out.film("discord-muted", 0.1, 0.0, |_| {
        faces::cut(discord(&icon::MICROPHONE, 0.0), 1.0, muted)
    })?;
    out.film("discord-hear", ICON, 0.0, |t| {
        let label = tr("Casque ouvert", "Hearing");
        faces::cut(discord(&icon::HEADSET, t), 0.0, label)
    })?;
    for (name, icon, label) in [
        (
            "discord-voice",
            &icon::PEOPLE,
            tr("Salon vocal", "Voice room"),
        ),
        ("discord-text", &icon::MESSAGE, tr("général", "general")),
    ] {
        out.film(name, ICON, 0.0, |t| {
            faces::switch(discord(icon, t), 1.0, label)
        })?;
    }
    out.film("discord-leave", ICON, 0.0, |t| {
        let red = novydeck_sdk::face::Tint::new([214, 48, 58], [112, 18, 34]);
        let label = tr("Raccrocher", "Hang up");
        faces::switch((red, &icon::HANGUP, play(t)), 1.0, label)
    })?;
    for (name, icon, label, value, share, turn) in [
        (
            "discord-louder",
            &icon::SPEAKER,
            "Discord",
            "120 %",
            0.6,
            Turn::Up,
        ),
        (
            "discord-quieter",
            &icon::SPEAKER,
            "Discord",
            "80 %",
            0.4,
            Turn::Down,
        ),
        (
            "discord-mic",
            &icon::MICROPHONE,
            tr("Micro", "Microphone"),
            "80 %",
            0.8,
            Turn::Fixed,
        ),
    ] {
        out.film(name, ICON, 0.0, |t| {
            faces::dial(discord(icon, t), label, value, share, false, turn)
        })?;
    }
    Ok(())
}
