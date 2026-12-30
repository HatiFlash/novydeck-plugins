//! Raccourcis clavier envoyés à Windows, pour les logiciels qui n'ont pas d'autre commande.
use crate::tr;
use std::{mem::size_of, thread::sleep, time::Duration};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyNameTextW, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD,
    KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MAPVK_VK_TO_VSC,
};

pub const SHIFT: u16 = 0x10;
pub const CTRL: u16 = 0x11;
pub const ALT: u16 = 0x12;
/// Assez long pour un jeu qui lit le clavier image par image.
const HOLD: Duration = Duration::from_millis(50);
const MODIFIERS: [u16; 5] = [CTRL, ALT, SHIFT, 0x5B, 0x5C];

fn send(vk: u16, up: bool) -> bool {
    // Pavé de navigation et touches Windows : même code que le pavé numérique sans ce signe.
    let extended = matches!(vk, 0x21..=0x28 | 0x2C..=0x2E | 0x5B | 0x5C);
    let mut flags = if extended { KEYEVENTF_EXTENDEDKEY } else { 0 };
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    // SAFETY : appels sans pointeur, puis une structure complète passée avec sa vraie taille.
    unsafe {
        let ki = KEYBDINPUT {
            wVk: vk,
            wScan: MapVirtualKeyW(vk.into(), MAPVK_VK_TO_VSC) as u16,
            dwFlags: flags,
            time: 0,
            dwExtraInfo: 0,
        };
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki },
        };
        SendInput(1, &input, size_of::<INPUT>() as i32) == 1
    }
}
/// Appuie sur ce raccourci, puis relâche tout. Bloque un instant : à appeler hors du fil des touches.
pub fn press(keys: &[u16]) -> Result<(), String> {
    let refused = || {
        tr(
            "Windows a refusé le raccourci",
            "Windows refused the shortcut",
        )
        .to_owned()
    };
    let (mut order, main): (Vec<u16>, Vec<u16>) = keys.iter().partition(|k| MODIFIERS.contains(k));
    if main.is_empty() {
        return Err(tr("Aucun raccourci choisi", "No shortcut chosen").into());
    }
    order.extend(main);
    // Une touche déjà tenue par l'utilisateur reste la sienne.
    // SAFETY : lecture simple de l'état du clavier.
    order.retain(|key| unsafe { GetAsyncKeyState((*key).into()) } >= 0);
    let mut down = Vec::new();
    let mut ok = true;
    for key in order {
        ok = send(key, false);
        if !ok {
            break;
        }
        down.push(key);
    }
    if ok {
        sleep(HOLD);
    }
    for key in down.into_iter().rev() {
        ok &= send(key, true);
    }
    ok.then_some(()).ok_or_else(refused)
}

/// Une touche du clavier d'après sa place, comme la voient les jeux, quelle que soit la langue du
/// clavier. `far` : touche du pavé de navigation, ou de droite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub code: u16,
    pub far: bool,
}
impl Place {
    pub const fn new(code: u16) -> Self {
        Self { code, far: false }
    }
    pub const fn far(code: u16) -> Self {
        Self { code, far: true }
    }
    /// Enfonce ou relâche cette touche. `false` : Windows a refusé.
    pub fn send(self, down: bool) -> bool {
        let mut flags = KEYEVENTF_SCANCODE;
        if self.far {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if !down {
            flags |= KEYEVENTF_KEYUP;
        }
        let ki = KEYBDINPUT {
            wVk: 0,
            wScan: self.code,
            dwFlags: flags,
            time: 0,
            dwExtraInfo: 0,
        };
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki },
        };
        // SAFETY : une structure complète, passée avec sa vraie taille.
        unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) == 1 }
    }
    /// Nom de la touche, dans la langue et la disposition du clavier de l'utilisateur.
    pub fn name(self) -> String {
        let mut text = [0u16; 64];
        let which = i32::from(self.code) << 16 | i32::from(self.far) << 24;
        // SAFETY : tampon de la taille annoncée.
        let n = unsafe { GetKeyNameTextW(which, text.as_mut_ptr(), text.len() as i32) };
        String::from_utf16_lossy(&text[..n.clamp(0, 64) as usize])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::{
        Input::KeyboardAndMouse::{
            RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_SHIFT,
        },
        WindowsAndMessaging::{PeekMessageW, MSG, PM_REMOVE, WM_HOTKEY},
    };
    #[test]
    fn a_shortcut_needs_a_real_key() {
        assert!(press(&[]).is_err());
        assert!(press(&[CTRL, ALT]).is_err());
    }
    /// Réserve chaque raccourci auprès de Windows, l'envoie, et attend l'annonce de Windows.
    #[test]
    #[ignore = "envoie de vraies touches"]
    fn live_windows_hears_the_shortcut() {
        for (modifiers, keys) in [
            (MOD_ALT, vec![ALT, 0x79]),
            (MOD_ALT, vec![ALT, 0x78]),
            (MOD_ALT | MOD_SHIFT, vec![ALT, SHIFT, 0x79]),
            (MOD_CONTROL | MOD_SHIFT, vec![CTRL, SHIFT, 0x7C]),
        ] {
            let main = u32::from(*keys.last().unwrap());
            // SAFETY : raccourci réservé pour ce fil, puis rendu ; `msg` est une structure locale.
            unsafe {
                let reserved = RegisterHotKey(std::ptr::null_mut(), 1, modifiers, main);
                assert!(reserved != 0, "déjà pris : {keys:?}");
                press(&keys).unwrap();
                sleep(Duration::from_millis(100));
                let mut msg: MSG = std::mem::zeroed();
                let null = std::ptr::null_mut();
                let heard = PeekMessageW(&mut msg, null, WM_HOTKEY, WM_HOTKEY, PM_REMOVE) != 0;
                UnregisterHotKey(null, 1);
                assert!(heard, "non reçu : {keys:?}");
                for key in &keys {
                    let held = GetAsyncKeyState((*key).into()) < 0;
                    assert!(!held, "touche restée enfoncée : {key:#x}");
                }
                println!("reçu : {keys:?}");
            }
        }
    }
}
