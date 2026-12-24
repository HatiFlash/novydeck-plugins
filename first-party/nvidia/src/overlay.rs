//! Capture, relecture et statistiques : l'application NVIDIA les commande par raccourcis clavier.
//! Le plugin lit ceux que l'utilisateur y a choisis.
use novydeck_sdk::{
    keys::{ALT, CTRL, SHIFT},
    tr,
};
use std::mem::{size_of, zeroed};
use windows_sys::Win32::{
    Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
        Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_ANY},
    },
};

/// Commande, nom dans les réglages de NVIDIA, raccourci d'origine.
pub const COMMANDS: [(&str, &str, &[u16]); 10] = [
    ("save", "DVRHKey", &[ALT, 0x79]),
    ("instant", "IRToggleHKey", &[ALT, SHIFT, 0x79]),
    ("record", "ManualHKey", &[ALT, 0x78]),
    ("screenshot", "ScreenshotHKey", &[ALT, 0x70]),
    ("overlay", "GFEOverlayHKeyV2", &[ALT, 0x5A]),
    ("stats", "PMOCOverlayHKey", &[ALT, 0x52]),
    ("layout", "PMOCOverlayCycleHKey", &[ALT, SHIFT, 0x52]),
    ("photo", "AnselUIHKey", &[ALT, 0x71]),
    ("filters", "FSUIHKeyV1", &[ALT, 0x72]),
    ("mic", "MicToggleHKey", &[CTRL, ALT, 0x4D]),
];

fn read(name: &str) -> Option<u16> {
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let path = wide("Software\\NVIDIA Corporation\\Global\\ShadowPlay\\NVSPCAPS");
    let (name, mut data, mut size) = (wide(name), [0u8; 16], 16u32);
    // SAFETY : chaînes terminées par zéro et tampon de la taille annoncée.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            path.as_ptr(),
            name.as_ptr(),
            RRF_RT_ANY,
            std::ptr::null_mut(),
            data.as_mut_ptr().cast(),
            &mut size,
        )
    };
    (status == 0 && size > 0).then(|| u16::from(data[0]))
}
fn chosen(value: &str, original: &[u16], read: impl Fn(&str) -> Option<u16>) -> Vec<u16> {
    let Some(count) = read(&format!("{value}Count")) else {
        return original.to_vec();
    };
    // Zéro touche : l'utilisateur a retiré ce raccourci.
    let keys: Option<Vec<_>> = (0..count.min(6))
        .map(|i| read(&format!("{value}{i}")))
        .collect();
    keys.unwrap_or_else(|| original.to_vec())
}
/// Touches à envoyer pour cette commande.
pub fn shortcut(command: &str) -> Result<Vec<u16>, String> {
    COMMANDS
        .iter()
        .find(|(name, ..)| *name == command)
        .map(|(_, value, original)| chosen(value, original, read))
        .filter(|keys| !keys.is_empty())
        .ok_or_else(|| {
            tr(
                "Raccourci à choisir dans l'application NVIDIA",
                "Choose this shortcut in the NVIDIA app",
            )
            .to_owned()
        })
}
/// L'overlay tourne-t-il ? Sans lui, ces raccourcis ne font rien.
pub fn running() -> bool {
    // SAFETY : structure remise à zéro avec sa taille ; la poignée est fermée ici.
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if all == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut one: PROCESSENTRY32W = zeroed();
        one.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(all, &mut one) != 0;
        let mut found = false;
        while more && !found {
            let end = one.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            let name = String::from_utf16_lossy(&one.szExeFile[..end]);
            // Application NVIDIA, ou l'ancien GeForce Experience.
            found = ["NVIDIA Overlay.exe", "NVIDIA Share.exe"].contains(&name.as_str());
            more = Process32NextW(all, &mut one) != 0;
        }
        CloseHandle(all);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_users_own_shortcut_wins() {
        let mine = |name: &str| match name {
            "DVRHKeyCount" => Some(2),
            "DVRHKey0" => Some(CTRL),
            "DVRHKey1" => Some(0x53),
            "ManualHKeyCount" => Some(0),
            _ => None,
        };
        assert_eq!(chosen("DVRHKey", &[ALT, 0x79], mine), [CTRL, 0x53]);
        assert_eq!(chosen("ManualHKey", &[ALT, 0x78], mine), [0u16; 0]);
        assert_eq!(chosen("IRToggleHKey", &[ALT, 0x79], mine), [ALT, 0x79]);
    }
    #[test]
    fn an_unknown_command_is_refused() {
        assert!(shortcut("erase").is_err());
    }
}
