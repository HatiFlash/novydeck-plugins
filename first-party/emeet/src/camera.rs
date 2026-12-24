//! Réglages d'image de la caméra, par l'interface standard de Windows (UVC).
//! Ils se règlent même quand un autre logiciel affiche l'image : rien n'est ouvert ni coupé.
use windows::{
    core::{w, Interface, VARIANT},
    Win32::{
        Media::{
            DirectShow::{IAMCameraControl, IAMVideoProcAmp, IBaseFilter, ICreateDevEnum},
            MediaFoundation::{CLSID_SystemDeviceEnum, CLSID_VideoInputDeviceCategory},
        },
        System::Com::{
            CoCreateInstance, CoInitializeEx, IMoniker, StructuredStorage::IPropertyBag,
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
        },
    },
};

/// Identifiant USB d'EMEET.
pub const VENDOR: &str = "vid_328f";

/// Un réglage de la caméra. Le numéro est celui de Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Control {
    Image(i32),
    Lens(i32),
}
pub const BRIGHTNESS: Control = Control::Image(0);
pub const CONTRAST: Control = Control::Image(1);
pub const HUE: Control = Control::Image(2);
pub const SATURATION: Control = Control::Image(3);
pub const SHARPNESS: Control = Control::Image(4);
pub const GAMMA: Control = Control::Image(5);
pub const WHITE_BALANCE: Control = Control::Image(7);
pub const GAIN: Control = Control::Image(9);
pub const ZOOM: Control = Control::Lens(3);
pub const EXPOSURE: Control = Control::Lens(4);
pub const FOCUS: Control = Control::Lens(6);
/// Réglages proposés, avec leur nom dans les réglages d'une touche.
pub const SETTINGS: [(&str, Control); 10] = [
    ("brightness", BRIGHTNESS),
    ("contrast", CONTRAST),
    ("saturation", SATURATION),
    ("white", WHITE_BALANCE),
    ("exposure", EXPOSURE),
    ("gain", GAIN),
    ("sharpness", SHARPNESS),
    ("gamma", GAMMA),
    ("hue", HUE),
    ("focus", FOCUS),
];

const AUTO: i32 = 1;
const MANUAL: i32 = 2;

/// Valeur d'un réglage, avec ses bornes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level {
    pub value: i32,
    pub min: i32,
    pub max: i32,
    pub step: i32,
    pub normal: i32,
    pub auto: bool,
    pub can_auto: bool,
}
impl Level {
    /// Place de la valeur entre ses bornes, de 0 à 1.
    pub fn share(&self) -> f32 {
        if self.max <= self.min {
            return 0.0;
        }
        (self.value - self.min) as f32 / (self.max - self.min) as f32
    }
    /// Valeur à cette place, sur un cran que la caméra accepte.
    pub fn at(&self, share: f32) -> i32 {
        let step = self.step.max(1);
        let raw = share.clamp(0.0, 1.0) * (self.max - self.min) as f32 / step as f32;
        (self.min + raw.round() as i32 * step).min(self.max)
    }
}

pub struct Camera {
    pub name: String,
    pub path: String,
    image: Option<IAMVideoProcAmp>,
    lens: Option<IAMCameraControl>,
}
fn text(bag: &IPropertyBag, name: windows::core::PCWSTR) -> String {
    let mut value = VARIANT::default();
    unsafe { bag.Read(name, &mut value, None) }
        .ok()
        .and_then(|()| windows::core::BSTR::try_from(&value).ok())
        .map(|text| text.to_string())
        .unwrap_or_default()
}
/// À appeler une fois sur le fil qui parle à la caméra.
pub fn start() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}
impl Camera {
    /// Première caméra EMEET branchée. La caméra virtuelle du logiciel n'en est pas une.
    pub fn find() -> Result<Option<Self>, String> {
        let error = |e: windows::core::Error| e.to_string();
        unsafe {
            let devices: ICreateDevEnum =
                CoCreateInstance(&CLSID_SystemDeviceEnum, None, CLSCTX_INPROC_SERVER)
                    .map_err(error)?;
            let mut list = None;
            devices
                .CreateClassEnumerator(&CLSID_VideoInputDeviceCategory, &mut list, 0)
                .map_err(error)?;
            let Some(list) = list else { return Ok(None) };
            loop {
                let mut found: [Option<IMoniker>; 1] = [None];
                let mut count = 0;
                if list.Next(&mut found, Some(&mut count)).is_err() || count == 0 {
                    return Ok(None);
                }
                let Some(moniker) = found[0].take() else {
                    return Ok(None);
                };
                let Ok(bag) = moniker.BindToStorage::<_, _, IPropertyBag>(None, None) else {
                    continue;
                };
                let path = text(&bag, w!("DevicePath")).to_lowercase();
                if !path.contains(VENDOR) {
                    continue;
                }
                let filter: IBaseFilter = moniker.BindToObject(None, None).map_err(error)?;
                return Ok(Some(Self {
                    name: text(&bag, w!("FriendlyName")),
                    path,
                    image: filter.cast().ok(),
                    lens: filter.cast().ok(),
                }));
            }
        }
    }
    pub fn get(&self, control: Control) -> Result<Level, String> {
        let (mut min, mut max, mut step, mut normal, mut caps) = (0, 0, 0, 0, 0);
        let (mut value, mut flags) = (0, 0);
        unsafe {
            match (control, &self.image, &self.lens) {
                (Control::Image(id), Some(image), _) => image
                    .GetRange(id, &mut min, &mut max, &mut step, &mut normal, &mut caps)
                    .and_then(|()| image.Get(id, &mut value, &mut flags)),
                (Control::Lens(id), _, Some(lens)) => lens
                    .GetRange(id, &mut min, &mut max, &mut step, &mut normal, &mut caps)
                    .and_then(|()| lens.Get(id, &mut value, &mut flags)),
                _ => return Err("unsupported".into()),
            }
        }
        .map_err(|e| e.to_string())?;
        Ok(Level {
            value,
            min,
            max,
            step,
            normal,
            auto: flags & AUTO != 0,
            can_auto: caps & AUTO != 0,
        })
    }
    pub fn set(&self, control: Control, value: i32, auto: bool) -> Result<(), String> {
        let flags = if auto { AUTO } else { MANUAL };
        unsafe {
            match (control, &self.image, &self.lens) {
                (Control::Image(id), Some(image), _) => image.Set(id, value, flags),
                (Control::Lens(id), _, Some(lens)) => lens.Set(id, value, flags),
                _ => return Err("unsupported".into()),
            }
        }
        .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_share_lands_on_a_step_of_the_camera() {
        let level = Level {
            value: 5000,
            min: 2300,
            max: 7500,
            step: 100,
            normal: 5000,
            auto: false,
            can_auto: true,
        };
        assert_eq!(level.at(0.0), 2300);
        assert_eq!(level.at(1.0), 7500);
        assert_eq!(level.at(level.share()), 5000);
        assert_eq!((level.at(0.333) - 2300) % 100, 0);
    }
    /// Lecture seule sur la vraie caméra : `cargo test -p novydeck-emeet -- --ignored read_only`.
    #[test]
    #[ignore = "vraie caméra EMEET"]
    fn read_only_look_at_the_real_camera() {
        start();
        let camera = Camera::find().unwrap().expect("caméra EMEET branchée");
        println!("{} | {}", camera.name, camera.path);
        for (name, control) in SETTINGS.into_iter().chain([("zoom", ZOOM)]) {
            println!("{name}: {:?}", camera.get(control));
        }
    }
}
