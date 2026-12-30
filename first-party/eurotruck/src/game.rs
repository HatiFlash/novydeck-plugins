//! Le jeu lui-même : est-il ouvert, est-il devant, où range-t-il ses profils ?
use std::{
    ffi::OsString,
    mem::{size_of, zeroed},
    os::windows::ffi::OsStringExt,
    path::PathBuf,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
    System::{
        Com::CoTaskMemFree,
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
    },
    UI::{
        Shell::{FOLDERID_Documents, SHGetKnownFolderPath},
        WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
    },
};

/// Les deux jeux ont les mêmes commandes et rangent leurs réglages de la même façon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Game {
    Europe,
    America,
}
impl Game {
    pub fn name(self) -> &'static str {
        match self {
            Self::Europe => "Euro Truck Simulator 2",
            Self::America => "American Truck Simulator",
        }
    }
    fn of(program: &str) -> Option<Self> {
        match program.to_ascii_lowercase().as_str() {
            "eurotrucks2.exe" => Some(Self::Europe),
            "amtrucks.exe" => Some(Self::America),
            _ => None,
        }
    }
    /// Dossier du jeu dans « Documents », même déplacé ou confié à OneDrive.
    pub fn folder(self) -> Option<PathBuf> {
        let mut raw = std::ptr::null_mut();
        // SAFETY : Windows alloue la chaîne ; elle est lue jusqu'à son zéro, puis rendue.
        unsafe {
            let ok = SHGetKnownFolderPath(&FOLDERID_Documents, 0, std::ptr::null_mut(), &mut raw);
            let path = (ok == 0 && !raw.is_null()).then(|| {
                let long = (0..).take_while(|i| *raw.add(*i) != 0).count();
                PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(raw, long)))
            });
            CoTaskMemFree(raw.cast());
            path.map(|path| path.join(self.name()))
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    pub game: Option<Game>,
    /// Sa fenêtre reçoit le clavier.
    pub front: bool,
}
pub fn look() -> Seen {
    let mut front = 0u32;
    // SAFETY : une fenêtre absente laisse simplement `front` à zéro.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut front) };
    let mut seen = Seen::default();
    // SAFETY : structure remise à zéro avec sa taille ; la poignée est fermée ici.
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if all == INVALID_HANDLE_VALUE {
            return seen;
        }
        let mut one: PROCESSENTRY32W = zeroed();
        one.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(all, &mut one) != 0;
        while more && !seen.front {
            let end = one.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            if let Some(game) = Game::of(&String::from_utf16_lossy(&one.szExeFile[..end])) {
                seen.game = Some(game);
                seen.front = one.th32ProcessID == front;
            }
            more = Process32NextW(all, &mut one) != 0;
        }
        CloseHandle(all);
    }
    seen
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_two_games_are_known() {
        assert_eq!(Game::of("eurotrucks2.exe"), Some(Game::Europe));
        assert_eq!(Game::of("AmTrucks.exe"), Some(Game::America));
        assert_eq!(Game::of("notepad.exe"), None);
        assert!(!look().front);
    }
    #[test]
    fn the_folder_is_in_documents() {
        let folder = Game::Europe.folder().unwrap();
        assert!(folder.ends_with("Euro Truck Simulator 2"), "{folder:?}");
        assert!(folder.is_absolute());
    }
}
