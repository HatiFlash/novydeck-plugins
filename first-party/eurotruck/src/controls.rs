//! Les touches que le joueur a choisies dans le jeu, lues dans `controls.sii`.
//! Le jeu y nomme les touches d'après leur place sur un clavier américain.
use novydeck_sdk::keys::Place;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

pub type Shortcut = Vec<Place>;

/// Touches d'origine du jeu, pour un joueur dont le fichier n'est pas lisible.
const ORIGINAL: [(&str, &str); 24] = [
    ("engine", "e"),
    ("light", "l"),
    ("hblight", "k"),
    ("lighthorn", "j"),
    ("beacon", "o"),
    ("lblinker", "lbracket"),
    ("rblinker", "rbracket"),
    ("flasher4way", "f"),
    ("horn", "h"),
    ("airhorn", "n"),
    ("wipers", "p"),
    ("parkingbrake", "space"),
    ("motorbrake", "b"),
    ("retarderup", "semicolon"),
    ("retarderdown", "apostrophe"),
    ("cruiectrl", "c"),
    ("gearup", "lshift"),
    ("geardown", "lctrl"),
    ("attach", "t"),
    ("activate", "enter"),
    ("navmap", "m"),
    ("radio", "r"),
    ("showmirrors", "f2"),
    ("screenshot", "f10"),
];

/// Place d'une touche nommée par le jeu.
pub fn place(name: &str) -> Option<Place> {
    const ROWS: [(&str, u16); 3] = [("qwertyuiop", 0x10), ("asdfghjkl", 0x1E), ("zxcvbnm", 0x2C)];
    if let [letter] = name.as_bytes() {
        let letter = char::from(*letter);
        return ROWS
            .iter()
            .find_map(|(row, first)| Some(Place::new(first + row.find(letter)? as u16)));
    }
    if let Some(n) = name.strip_prefix("key").and_then(|n| n.parse::<u16>().ok()) {
        return (n < 10).then(|| Place::new(if n == 0 { 0x0B } else { n + 1 }));
    }
    if let Some(n) = name
        .strip_prefix("num")
        .and_then(|n| n.parse::<usize>().ok())
    {
        const PAD: [u16; 10] = [0x52, 0x4F, 0x50, 0x51, 0x4B, 0x4C, 0x4D, 0x47, 0x48, 0x49];
        return PAD.get(n).copied().map(Place::new);
    }
    if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()) {
        return match n {
            1..=10 => Some(Place::new(0x3A + n)),
            11 | 12 => Some(Place::new(0x4C + n)),
            _ => None,
        };
    }
    Some(match name {
        "esc" => Place::new(0x01),
        "minus" => Place::new(0x0C),
        "equal" => Place::new(0x0D),
        "backspace" => Place::new(0x0E),
        "tab" => Place::new(0x0F),
        "lbracket" => Place::new(0x1A),
        "rbracket" => Place::new(0x1B),
        "enter" => Place::new(0x1C),
        "lctrl" => Place::new(0x1D),
        "semicolon" => Place::new(0x27),
        "apostrophe" => Place::new(0x28),
        "grave" => Place::new(0x29),
        "lshift" => Place::new(0x2A),
        "bslash" => Place::new(0x2B),
        "comma" => Place::new(0x33),
        "period" => Place::new(0x34),
        "slash" => Place::new(0x35),
        "rshift" => Place::new(0x36),
        "nummultiply" => Place::new(0x37),
        "lalt" => Place::new(0x38),
        "space" => Place::new(0x39),
        "caps" => Place::new(0x3A),
        "scrollock" => Place::new(0x46),
        "numminus" => Place::new(0x4A),
        "numplus" => Place::new(0x4E),
        "numperiod" => Place::new(0x53),
        "numenter" => Place::far(0x1C),
        "rctrl" => Place::far(0x1D),
        "numslash" => Place::far(0x35),
        "ralt" => Place::far(0x38),
        "numlock" => Place::far(0x45),
        "home" => Place::far(0x47),
        "uarrow" => Place::far(0x48),
        "pgup" => Place::far(0x49),
        "larrow" => Place::far(0x4B),
        "rarrow" => Place::far(0x4D),
        "end" => Place::far(0x4F),
        "darrow" => Place::far(0x50),
        "pgdn" => Place::far(0x51),
        "ins" => Place::far(0x52),
        "del" => Place::far(0x53),
        _ => return None,
    })
}
/// Touche choisie dans les réglages du plugin : code du navigateur, qui désigne aussi une place.
pub fn chosen(code: &str) -> Option<Place> {
    let lower = code.to_ascii_lowercase();
    if let Some(letter) = lower.strip_prefix("key") {
        return place(letter).filter(|_| letter.len() == 1);
    }
    if let Some(digit) = lower.strip_prefix("digit") {
        return place(&format!("key{digit}"));
    }
    if let Some(pad) = lower.strip_prefix("numpad") {
        return place(&match pad {
            "decimal" => "numperiod".into(),
            "divide" => "numslash".into(),
            "add" => "numplus".into(),
            "subtract" => "numminus".into(),
            _ => format!("num{pad}"),
        });
    }
    place(match lower.as_str() {
        "bracketleft" => "lbracket",
        "bracketright" => "rbracket",
        "quote" => "apostrophe",
        "backquote" => "grave",
        "backslash" => "bslash",
        "shiftleft" => "lshift",
        "shiftright" => "rshift",
        "controlleft" => "lctrl",
        "controlright" => "rctrl",
        "altleft" => "lalt",
        "altright" => "ralt",
        "capslock" => "caps",
        "scrolllock" => "scrollock",
        "arrowup" => "uarrow",
        "arrowdown" => "darrow",
        "arrowleft" => "larrow",
        "arrowright" => "rarrow",
        "pageup" => "pgup",
        "pagedown" => "pgdn",
        "insert" => "ins",
        "delete" => "del",
        "intlbackslash" => return Some(Place::new(0x56)),
        same => same,
    })
}

/// `keyboard.l?0`, seul ou réuni par `&` à d'autres touches.
fn together(text: &str) -> Option<Shortcut> {
    text.split('&')
        .map(|one| place(one.trim().strip_prefix("keyboard.")?.strip_suffix("?0")?))
        .collect()
}
/// Une des façons de déclencher une commande. `None` : volant, manette, ou écriture inconnue.
fn way(text: &str) -> Option<Shortcut> {
    let text = text.trim();
    let Some(inside) = text.strip_prefix("modifier(") else {
        return together(text);
    };
    let (with, key) = inside.strip_suffix(')')?.split_once(',')?;
    let before: &[&str] = match with.trim() {
        "no_modifier" => &[],
        "shift_only" => &["lshift"],
        "ctrl_only" => &["lctrl"],
        "alt_only" => &["lalt"],
        "ctr_shf" => &["lctrl", "lshift"],
        _ => return None,
    };
    let mut keys: Shortcut = before.iter().filter_map(|name| place(name)).collect();
    keys.extend(together(key)?);
    Some(keys)
}
/// Commande → touches du clavier. Une commande sans touche n'y est pas.
pub fn parse(text: &str) -> Option<HashMap<String, Shortcut>> {
    // Un fichier chiffré ou compressé ne commence pas ainsi.
    if !text.trim_start_matches('\u{feff}').starts_with("SiiNunit") {
        return None;
    }
    let mut found = HashMap::new();
    for line in text.lines() {
        let Some((_, rest)) = line.split_once("\"mix ") else {
            continue;
        };
        let Some((name, rest)) = rest.split_once(" `") else {
            continue;
        };
        let expression = rest.split('`').next().unwrap_or_default();
        if let Some(keys) = expression.split('|').find_map(way) {
            found.entry(name.to_owned()).or_insert(keys);
        }
    }
    Some(found)
}
pub fn original() -> HashMap<String, Shortcut> {
    ORIGINAL
        .iter()
        .filter_map(|(name, key)| Some((name.to_string(), vec![place(key)?])))
        .collect()
}

/// Dernier moment où un profil a servi.
fn used(folder: &Path) -> Option<SystemTime> {
    [
        "controls.sii",
        "profile.sii",
        "config_local.cfg",
        "config.cfg",
    ]
    .iter()
    .filter_map(|name| fs::metadata(folder.join(name)).ok()?.modified().ok())
    .max()
}
/// `controls.sii` du profil joué en dernier, qu'il soit sur le PC ou dans le nuage de Steam.
pub fn latest(game: &Path) -> Option<PathBuf> {
    ["profiles", "steam_profiles"]
        .iter()
        .filter_map(|kind| fs::read_dir(game.join(kind)).ok())
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|folder| folder.join("controls.sii").is_file())
        .max_by_key(|folder| used(folder))
        .map(|folder| folder.join("controls.sii"))
}

#[cfg(test)]
mod tests {
    use super::*;
    const FILE: &str = r#"SiiNunit
{
input_config : _nameless.226.09af.a860 {
 config_lines: 8
 config_lines[0]: "device keyboard `sys.keyboard`"
 config_lines[200]: "mix parkingbrake `keyboard.b?0 | joy.b9?0 | semantical.parkingbrake?0`"
 config_lines[201]: "mix wipers `unbound?0 | joy.pov1_down?0 | semantical.wipers?0`"
 config_lines[202]: "mix horn `joy.b24?0 | keyboard.num5?0 | semantical.horn?0`"
 config_lines[203]: "mix teleport `modifier(ctrl_only, keyboard.f9?0)`"
 config_lines[204]: "mix copy `modifier(ctrl_only, keyboard.c?0) || modifier(ctrl_only, keyboard.ins?0)`"
 config_lines[205]: "mix sndeditdata `keyboard.lalt?0 & keyboard.d?0`"
 config_lines[206]: "mix airhorn `semantical.airhorn?0`"
 config_lines[207]: "mix dsteerleft `sel(c_keyb, keyboard.a?0, 0)`"
}
}"#;
    #[test]
    fn the_players_own_keys_are_read() {
        let keys = parse(FILE).unwrap();
        assert_eq!(keys["parkingbrake"], [Place::new(0x30)]);
        // La touche peut venir après un bouton de volant.
        assert_eq!(keys["horn"], [Place::new(0x4C)]);
        assert_eq!(keys["teleport"], [Place::new(0x1D), Place::new(0x43)]);
        assert_eq!(keys["copy"], [Place::new(0x1D), Place::new(0x2E)]);
        assert_eq!(keys["sndeditdata"], [Place::new(0x38), Place::new(0x20)]);
        // Sans touche de clavier, rien n'est inventé.
        for none in ["wipers", "airhorn", "dsteerleft"] {
            assert!(!keys.contains_key(none), "{none}");
        }
    }
    #[test]
    fn an_unreadable_file_falls_back_to_the_original_keys() {
        assert!(parse("ScsC\u{1}\u{2}").is_none());
        let keys = original();
        assert_eq!(keys.len(), ORIGINAL.len());
        assert_eq!(keys["light"], [Place::new(0x26)]);
        assert_eq!(keys["gearup"], [Place::new(0x2A)]);
    }
    #[test]
    fn a_key_chosen_in_the_settings_is_the_same_place() {
        for (code, name) in [
            ("KeyL", "l"),
            ("Digit0", "key0"),
            ("Numpad5", "num5"),
            ("NumpadEnter", "numenter"),
            ("NumpadMultiply", "nummultiply"),
            ("BracketLeft", "lbracket"),
            ("F12", "f12"),
            ("Space", "space"),
            ("ArrowUp", "uarrow"),
            ("ControlRight", "rctrl"),
        ] {
            assert_eq!(chosen(code), place(name), "{code}");
            assert!(chosen(code).is_some(), "{code}");
        }
        assert_eq!(chosen("MediaPlayPause"), None);
        assert_eq!(chosen(""), None);
    }
    #[test]
    fn the_last_played_profile_wins() {
        let game = std::env::temp_dir().join(format!("novydeck-truck-{}", std::process::id()));
        let (old, new) = (game.join("profiles/41"), game.join("steam_profiles/42"));
        for (folder, age) in [(&old, 3600), (&new, 0)] {
            fs::create_dir_all(folder).unwrap();
            let file = fs::File::create(folder.join("controls.sii")).unwrap();
            let when = SystemTime::now() - std::time::Duration::from_secs(age);
            file.set_modified(when).unwrap();
        }
        fs::create_dir_all(game.join("profiles/vide")).unwrap();
        assert_eq!(latest(&game), Some(new.join("controls.sii")));
        assert_eq!(latest(&game.join("absent")), None);
        fs::remove_dir_all(game).unwrap();
    }
}
