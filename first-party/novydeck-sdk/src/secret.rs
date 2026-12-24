//! Accès à un compte : chiffré par Windows pour la session de l'utilisateur, hors des profils.
use crate::tr;
use std::{fs, io::ErrorKind, path::PathBuf};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    },
};

/// `plugin` : l'identifiant complet, comme `com.novydeck.youtube`.
fn path(plugin: &str) -> Result<PathBuf, String> {
    Ok(PathBuf::from(
        std::env::var_os("APPDATA").ok_or(tr("Dossier introuvable", "Folder not found"))?,
    )
    .join("NovyDeck/plugins")
    .join(plugin)
    .join("secrets.bin"))
}
fn crypt(data: &[u8], decrypt: bool) -> Result<Vec<u8>, String> {
    let failed = || {
        tr(
            "Chiffrement Windows indisponible",
            "Windows encryption unavailable",
        )
        .to_owned()
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len().try_into().map_err(|_| failed())?,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    // SAFETY : `input` vit pendant l'appel ; Windows alloue `output`, copié puis libéré ici.
    unsafe {
        let ok = if decrypt {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptProtectData(
                &input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(failed());
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData as *mut _);
        Ok(bytes)
    }
}
pub fn load(plugin: &str) -> Result<Option<Vec<u8>>, String> {
    match fs::read(path(plugin)?) {
        Ok(bytes) => crypt(&bytes, true).map(Some),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => Err(tr("Compte illisible", "Account unreadable").into()),
    }
}
pub fn save(plugin: &str, plain: &[u8]) -> Result<(), String> {
    let failed = |_| tr("Enregistrement impossible", "Could not save").to_owned();
    let path = path(plugin)?;
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(failed)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, crypt(plain, false)?).map_err(failed)?;
    fs::rename(tmp, path).map_err(failed)
}
pub fn forget(plugin: &str) -> Result<(), String> {
    match fs::remove_file(path(plugin)?) {
        Err(e) if e.kind() != ErrorKind::NotFound => {
            Err(tr("Suppression impossible", "Could not delete").into())
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_encrypts_the_account() {
        let hidden = crypt(b"jeton", false).unwrap();
        assert!(!hidden.windows(5).any(|w| w == b"jeton"));
        assert_eq!(crypt(&hidden, true).unwrap(), b"jeton");
    }
}
