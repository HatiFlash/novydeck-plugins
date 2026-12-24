//! Voyant de la caméra, par sa commande propre (HID). Même trame qu'EMEET Studio :
//! `09`, famille, groupe, commande, longueur deux fois, puis les données.
use std::time::{Duration, Instant};
use windows::{
    core::{GUID, HSTRING, PCWSTR},
    Win32::{
        Devices::{
            DeviceAndDriverInstallation::{
                SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
                SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT,
                SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
            },
            HumanInterfaceDevice::{
                HidD_FreePreparsedData, HidD_GetHidGuid, HidD_GetPreparsedData, HidP_GetCaps,
                HIDP_CAPS, PHIDP_PREPARSED_DATA,
            },
        },
        Foundation::{CloseHandle, HANDLE},
        Storage::FileSystem::{
            CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, FILE_GENERIC_READ,
            FILE_GENERIC_WRITE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        },
        System::IO::{CancelIo, GetOverlappedResultEx, OVERLAPPED},
    },
};

pub type Rgb = [u8; 3];
const GET: [u8; 3] = [0x02, 0x02, 0x03];
const SET: [u8; 3] = [0x02, 0x02, 0x02];
const WAIT: u32 = 400;

pub fn frame([family, group, command]: [u8; 3], data: &[u8], size: usize) -> Vec<u8> {
    let length = (data.len() as u16).to_be_bytes();
    let mut out = vec![0x09, family, group, command];
    out.extend(length);
    out.extend(length);
    out.extend(data);
    out.resize(size.max(out.len()), 0);
    out
}
/// Données d'une réponse à cette commande ; rien si la trame est autre chose.
pub fn answer([family, group, command]: [u8; 3], raw: &[u8]) -> Option<&[u8]> {
    let head = raw.get(..8)?;
    if head[..4] != [0x09, family, group, command] {
        return None;
    }
    raw.get(8..8 + u16::from_be_bytes([head[4], head[5]]) as usize)
}

struct Hid {
    handle: HANDLE,
    input: usize,
    output: usize,
}
impl Drop for Hid {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}
fn paths() -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let guid: GUID = HidD_GetHidGuid();
        let Ok(set) = SetupDiGetClassDevsW(
            Some(&guid),
            PCWSTR::null(),
            None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        ) else {
            return out;
        };
        for index in 0.. {
            let mut data = SP_DEVICE_INTERFACE_DATA {
                cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiEnumDeviceInterfaces(set, None, &guid, index, &mut data).is_err() {
                break;
            }
            // Un tampon aligné : la structure de Windows se termine par le chemin.
            let mut buffer = [0u32; 512];
            let detail = buffer
                .as_mut_ptr()
                .cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
            (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            let size = size_of_val(&buffer) as u32;
            if SetupDiGetDeviceInterfaceDetailW(set, &data, Some(detail), size, None, None).is_ok()
            {
                let start = std::ptr::addr_of!((*detail).DevicePath).cast::<u16>();
                out.push(PCWSTR(start).to_string().unwrap_or_default());
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    out
}
impl Hid {
    /// Ouvre la commande de la même caméra que `camera` (chemin de l'image).
    fn open(camera: &str) -> Result<Self, String> {
        let product = camera
            .find("vid_328f&pid_")
            .and_then(|at| camera.get(at..at + 17))
            .ok_or("no camera")?;
        let path = paths()
            .into_iter()
            .find(|path| path.to_lowercase().contains(product))
            .ok_or("no light control")?;
        unsafe {
            let handle = CreateFileW(
                &HSTRING::from(path),
                (FILE_GENERIC_READ | FILE_GENERIC_WRITE).0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                None,
            )
            .map_err(|e| e.to_string())?;
            let mut hid = Self {
                handle,
                input: 0,
                output: 0,
            };
            let mut parsed = PHIDP_PREPARSED_DATA::default();
            if HidD_GetPreparsedData(handle, &mut parsed).as_bool() {
                let mut caps = HIDP_CAPS::default();
                let _ = HidP_GetCaps(parsed, &mut caps);
                HidD_FreePreparsedData(parsed);
                hid.input = caps.InputReportByteLength as usize;
                hid.output = caps.OutputReportByteLength as usize;
            }
            Ok(hid)
        }
    }
    fn write(&self, bytes: &[u8]) -> Result<(), String> {
        let mut wait = OVERLAPPED::default();
        let mut done = 0;
        unsafe {
            let _ = WriteFile(self.handle, Some(bytes), None, Some(&mut wait));
            GetOverlappedResultEx(self.handle, &wait, &mut done, WAIT, false).map_err(|e| {
                let _ = CancelIo(self.handle);
                e.to_string()
            })
        }
    }
    fn read(&self) -> Option<Vec<u8>> {
        let mut bytes = vec![0; self.input.max(64)];
        let mut wait = OVERLAPPED::default();
        let mut done = 0;
        unsafe {
            let _ = ReadFile(self.handle, Some(&mut bytes), None, Some(&mut wait));
            if GetOverlappedResultEx(self.handle, &wait, &mut done, WAIT, false).is_err() {
                let _ = CancelIo(self.handle);
                // Le tampon reste vivant jusqu'à la fin réelle de la lecture annulée.
                let _ = GetOverlappedResultEx(self.handle, &wait, &mut done, u32::MAX, false);
                return None;
            }
        }
        bytes.truncate(done as usize);
        Some(bytes)
    }
}
/// Couleur actuelle du voyant.
pub fn color(camera: &str) -> Result<Rgb, String> {
    let hid = Hid::open(camera)?;
    hid.write(&frame(GET, &[0], hid.output))?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(900) {
        let Some(raw) = hid.read() else { break };
        if let Some(&[_, r, g, b, ..]) = answer(GET, &raw) {
            return Ok([r, g, b]);
        }
    }
    Err("no answer".into())
}
pub fn set_color(camera: &str, [r, g, b]: Rgb) -> Result<(), String> {
    let hid = Hid::open(camera)?;
    hid.write(&frame(SET, &[0, r, g, b], hid.output))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frames_match_those_seen_on_a_c60e() {
        assert_eq!(
            frame(SET, &[0, 0, 0xdd, 0xff], 0),
            [9, 2, 2, 2, 0, 4, 0, 4, 0, 0, 0xdd, 0xff]
        );
        assert_eq!(frame(GET, &[0], 32).len(), 32);
        // Réponse relevée sur la caméra, complétée par des zéros.
        let raw = [9, 2, 2, 3, 0, 4, 0, 4, 0, 0, 0xdd, 0xff, 0, 0, 0];
        assert_eq!(answer(GET, &raw), Some(&[0, 0, 0xdd, 0xff][..]));
        assert_eq!(answer(SET, &raw), None);
        assert_eq!(answer(GET, &raw[..9]), None);
    }
    #[test]
    #[ignore = "vraie caméra EMEET"]
    fn read_only_light_of_the_real_camera() {
        crate::camera::start();
        let camera = crate::camera::Camera::find().unwrap().unwrap();
        let hid = Hid::open(&camera.path).unwrap();
        println!("rapports : {} reçus, {} envoyés", hid.input, hid.output);
        println!("voyant : {:?}", color(&camera.path));
    }
}
