use std::{collections::HashMap, mem::{size_of, zeroed}, ptr::{null, null_mut}, time::{Duration, Instant}};
use novydeck_sdk::{face::{self, Smooth}, faces::{self, tints}, tr, Client, Event, Plugin};
use windows_sys::Win32::{Foundation::FILETIME, System::{Threading::GetSystemTimes, SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX}, Performance::*}};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};

const CPU: &str = "com.novydeck.sysmonitor.cpu";
const RAM: &str = "com.novydeck.sysmonitor.ram";
const GPU: &str = "com.novydeck.sysmonitor.gpu";
const TEMP: &str = "com.novydeck.sysmonitor.temperature";
fn ratio(v: Option<f64>) -> Option<f32> { v.filter(|n| n.is_finite()).map(|n| (n.clamp(0.0,100.0)/100.0) as f32) }
fn kelvin_to_celsius(kelvin: f64) -> Option<f64> {
    let c = kelvin - 273.15;
    (kelvin.is_finite() && (0.0..=125.0).contains(&c)).then_some(c)
}
fn ticks(f: FILETIME) -> u64 { ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64 }
fn cpu_times() -> Option<(u64,u64)> {
    unsafe { let (mut idle,mut kernel,mut user)=(zeroed(),zeroed(),zeroed());
        if GetSystemTimes(&mut idle,&mut kernel,&mut user)==0 { None } else { Some((ticks(idle),ticks(kernel)+ticks(user))) } }
}
fn cpu_load(before: (u64,u64), after: (u64,u64)) -> Option<f64> {
    let total=after.1.checked_sub(before.1)?; let idle=after.0.checked_sub(before.0)?;
    (total>0).then(|| 100.0*(1.0-idle as f64/total as f64))
}
fn memory() -> Option<(f64,f64)> {
    unsafe { let mut m: MEMORYSTATUSEX=zeroed(); m.dwLength=size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut m)==0 || m.ullTotalPhys==0 {None} else {
            Some((100.0*(m.ullTotalPhys-m.ullAvailPhys) as f64/m.ullTotalPhys as f64, (m.ullTotalPhys-m.ullAvailPhys) as f64/1073741824.0))
        } }
}
fn wide(s:&str)->Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }
// DXGI enumerates the adapter driving the primary desktop output first.
fn primary_luid() -> Option<(u32,u32)> {
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let desc = factory.EnumAdapters1(0).ok()?.GetDesc1().ok()?;
        Some((desc.AdapterLuid.HighPart as u32, desc.AdapterLuid.LowPart))
    }
}
fn engine_key(path:&str)->Option<((u32,u32),String)> {
    let path=path.to_ascii_lowercase();
    let instance=path.split('(').nth(1).unwrap_or(&path).split(')').next()?;
    let luid=instance.split("luid_0x").nth(1)?;
    let (high,rest)=luid.split_once("_0x")?;
    let low=rest.split('_').next()?;
    let engine=instance.split("_engtype_").nth(1)?.split('_').next()?;
    if engine.is_empty(){return None}
    Some(((u32::from_str_radix(high,16).ok()?,u32::from_str_radix(low,16).ok()?),engine.into()))
}
fn engine_usage<'a>(samples:impl IntoIterator<Item=(&'a ((u32,u32),String),f64)>, primary:(u32,u32))->Option<f64>{
    let mut by_engine: HashMap<&str,f64>=HashMap::new();
    for (key,value) in samples {
        if key.0==primary && value.is_finite() && value>=0.0 {
            *by_engine.entry(&key.1).or_default()+=value;
        }
    }
    by_engine.values().copied().reduce(f64::max).map(|v|v.clamp(0.0,100.0))
}
/// Un seul compteur groupé : Windows tient lui-même la liste des programmes à jour. Elle dépasse
/// 65 536 caractères sur un PC chargé, et la lire chemin par chemin rendait la carte « indisponible ».
struct GpuCounters { query: isize, counter: isize, primary:(u32,u32) }
impl GpuCounters {
    fn open() -> Option<Self> {
        let primary=primary_luid()?;
        unsafe {
            let mut query=0;
            if PdhOpenQueryW(null(),0,&mut query)!=0 {return None}
            let mut counters=Self {query,counter:0,primary};
            let path=wide("\\GPU Engine(*)\\Utilization Percentage");
            if PdhAddEnglishCounterW(query,path.as_ptr(),0,&mut counters.counter)!=0 {return None}
            PdhCollectQueryData(query);
            Some(counters)
        }
    }
    fn sample(&self)->Option<f64> {
        unsafe {
            if PdhCollectQueryData(self.query)!=0{return None}
            let (mut bytes,mut count)=(0,0);
            if PdhGetFormattedCounterArrayW(self.counter,PDH_FMT_DOUBLE,&mut bytes,&mut count,null_mut())!=PDH_MORE_DATA {return None}
            // Le tampon reçoit les éléments, puis leurs noms ; des u64 en garantissent l'alignement.
            let mut buffer=vec![0u64;(bytes as usize).div_ceil(8)];
            let items=buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if PdhGetFormattedCounterArrayW(self.counter,PDH_FMT_DOUBLE,&mut bytes,&mut count,items)!=0 {return None}
            let mut samples=Vec::new();
            for item in std::slice::from_raw_parts(items,count as usize) {
                let value=&item.FmtValue;
                if value.CStatus!=PDH_CSTATUS_VALID_DATA && value.CStatus!=PDH_CSTATUS_NEW_DATA {continue}
                let length=(0..).take_while(|&i| *item.szName.add(i)!=0).count();
                let name=String::from_utf16_lossy(std::slice::from_raw_parts(item.szName,length));
                if let Some(key)=engine_key(&name) { samples.push((key,value.Anonymous.doubleValue)); }
            }
            engine_usage(samples.iter().map(|(key,value)|(key,*value)),self.primary)
        }
    }
}
impl Drop for GpuCounters { fn drop(&mut self) {unsafe {PdhCloseQuery(self.query);} } }
// PDH thermal zones are ACPI zones, not guaranteed to be the CPU die sensor.
struct ThermalCounters { query: isize, counters: Vec<isize> }
impl ThermalCounters {
    fn open() -> Option<Self> {
        unsafe {
            let path=wide("\\Thermal Zone Information(*)\\Temperature");let mut len=0;
            if PdhExpandWildCardPathW(null(),path.as_ptr(),null_mut(),&mut len,0)!=PDH_MORE_DATA || len==0 || len>65536{return None}
            let mut paths=vec![0u16;len as usize];
            if PdhExpandWildCardPathW(null(),path.as_ptr(),paths.as_mut_ptr(),&mut len,0)!=0{return None}
            let mut query=0;
            if PdhOpenQueryW(null(),0,&mut query)!=0{return None}
            let mut counters=Vec::new();
            for part in paths.split(|c|*c==0).filter(|p|!p.is_empty()) {
                let mut path=part.to_vec();path.push(0);let mut counter=0;
                if PdhAddEnglishCounterW(query,path.as_ptr(),0,&mut counter)==0 { counters.push(counter); }
            }
            if counters.is_empty(){PdhCloseQuery(query);return None}
            Some(Self {query,counters})
        }
    }
    fn sample(&self)->Option<f64> {
        unsafe {
            if PdhCollectQueryData(self.query)!=0{return None}
            self.counters.iter().find_map(|counter|{
                let mut value:PDH_FMT_COUNTERVALUE=zeroed();
                if PdhGetFormattedCounterValue(*counter,PDH_FMT_DOUBLE,null_mut(),&mut value)==0 &&
                    (value.CStatus==PDH_CSTATUS_VALID_DATA || value.CStatus==PDH_CSTATUS_NEW_DATA) {
                    kelvin_to_celsius(value.Anonymous.doubleValue)
                } else {None}
            })
        }
    }
}
impl Drop for ThermalCounters {fn drop(&mut self){unsafe{PdhCloseQuery(self.query);} }}
/// Une demi-minute de courbe.
const HISTORY: usize = 60;
/// Deux fois plus vif que le Gestionnaire des tâches.
const PERIOD: Duration = Duration::from_millis(500);
/// Bien plus court que `PERIOD` : la touche affiche la valeur exacte avant la lecture suivante.
const GLIDE: Duration = Duration::from_millis(200);
fn smooth(value: f32) -> Smooth { Smooth::new(value).over(GLIDE) }
/// Une mesure affichée : elle glisse d'une valeur à l'autre et garde sa courbe récente.
struct Reading { known: bool, value: Smooth, history: Vec<f32> }
impl Default for Reading { fn default() -> Self { Self { known: false, value: smooth(0.0), history: Vec::new() } } }
impl Reading {
    fn set(&mut self, value: Option<f32>) {
        self.known = value.is_some();
        let Some(value) = value else { self.history.clear(); return };
        // Un frémissement ne mérite pas une animation.
        if (value - self.value.target()).abs() < 0.01 { self.value = smooth(value); } else { self.value.set(value); }
        if self.history.len() == HISTORY { self.history.remove(0); }
        self.history.push(value);
    }
    fn shown(&self, motion: bool) -> Option<f32> { self.known.then(|| if motion { self.value.now() } else { self.value.target() }) }
}
#[derive(Default)] struct Monitor {
    contexts: HashMap<String,String>, last: Option<Instant>, previous: Option<(u64,u64)>,
    gpu_counters: Option<GpuCounters>, thermal: Option<ThermalCounters>, nvml: Option<Option<nvml_wrapper::Nvml>>,
    cpu: Reading, ram: Reading, gpu: Reading, cpu_heat: Reading, gpu_heat: Reading, used: f64,
    /// Une image reste à envoyer, même sans mouvement.
    dirty: bool,
}
impl Monitor {
    fn shows(&self, action: &str) -> bool { self.contexts.values().any(|a| a == action) }
    fn gpu_load(&mut self) -> Option<f64> {
        if self.gpu_counters.is_none() { self.gpu_counters = GpuCounters::open(); }
        self.gpu_counters.as_ref()?.sample()
    }
    fn gpu_temperature(&mut self) -> Option<f64> {
        // nvml.dll est chargée une seule fois ; sans carte NVIDIA, on n'insiste pas.
        let nvml = self.nvml.get_or_insert_with(|| nvml_wrapper::Nvml::init().ok()).as_ref()?;
        let heat = nvml.device_by_index(0).ok()?.temperature(nvml_wrapper::enum_wrappers::device::TemperatureSensor::Gpu).ok()?;
        Some(f64::from(heat)).filter(|v| (0.0..=125.0).contains(v))
    }
    /// Seuls les capteurs des touches visibles sont lus.
    fn sample(&mut self) {
        if self.shows(CPU) {
            let now = cpu_times();
            let load = self.previous.zip(now).and_then(|(a,b)| cpu_load(a,b));
            self.previous = now;
            // Le tout premier relevé n'a pas encore de charge : on garde l'attente.
            if load.is_some() || now.is_none() { self.cpu.set(ratio(load)); }
        }
        if self.shows(RAM) {
            let ram = memory();
            self.ram.set(ratio(ram.map(|r| r.0)));
            self.used = ram.map_or(0.0, |r| r.1);
        }
        if self.shows(GPU) { let load = self.gpu_load(); self.gpu.set(ratio(load)); }
        if self.shows(TEMP) {
            if self.thermal.is_none() { self.thermal = ThermalCounters::open(); }
            let cpu = self.thermal.as_ref().and_then(ThermalCounters::sample);
            self.cpu_heat.set(cpu.map(|v| v as f32));
            let gpu = self.gpu_temperature();
            self.gpu_heat.set(gpu.map(|v| v as f32));
        }
    }
    fn draw(&self, action: &str, motion: bool) -> Option<face::Face> {
        let missing = |reading: &Reading| if reading.known { "" } else { tr("indisponible", "unavailable") };
        Some(match action {
            CPU => faces::gauge(tints::MONITOR, "CPU", self.cpu.shown(motion), "", &self.cpu.history),
            RAM => {
                let used = format!("{:.1} {}", self.used, tr("Go", "GB"));
                let used = if novydeck_sdk::french() { used.replace('.', ",") } else { used };
                let used = if novydeck_sdk::french() { used.replace('.', ",") } else { used };
                let detail = if self.ram.known { &used } else { missing(&self.ram) };
                faces::gauge(tints::RAM, "RAM", self.ram.shown(motion), detail, &self.ram.history)
            }
            GPU => faces::gauge(tints::GPU, "GPU", self.gpu.shown(motion), missing(&self.gpu), &self.gpu.history),
            TEMP => faces::temperatures([("CPU", self.cpu_heat.shown(motion)), ("GPU", self.gpu_heat.shown(motion))]),
            _ => return None,
        })
    }
    fn moving(&self, action: &str) -> bool {
        match action {
            CPU => self.cpu.value.moving(),
            RAM => self.ram.value.moving(),
            GPU => self.gpu.value.moving(),
            _ => self.cpu_heat.value.moving() || self.gpu_heat.value.moving(),
        }
    }
}
impl Plugin for Monitor {
    fn event(&mut self,event:Event,sdk:&mut Client)->Result<(),String> {
        match event.name.as_str() {
            "willAppear"=>{self.contexts.insert(event.context.clone(),event.action);self.last=None;self.dirty=true;},
            "willDisappear"=>{self.contexts.remove(&event.context);if self.contexts.is_empty(){self.gpu_counters=None;self.previous=None;}},
            "keyUp"=>{if self.contexts.contains_key(&event.context) {
                let opened=std::process::Command::new("taskmgr.exe").spawn();
                if let Err(e)=&opened {sdk.log(&format!("Task Manager: {e}"))?;sdk.alert(&event.context)?;}
            }},
            _=>{}
        }
        Ok(())
    }
    fn tick(&mut self,_sdk:&mut Client)->Result<(),String> {
        if self.contexts.is_empty() || self.last.is_some_and(|t|t.elapsed()<PERIOD){return Ok(())}
        self.last=Some(Instant::now());
        self.sample();
        self.dirty=true;
        Ok(())
    }
    fn frame(&mut self,sdk:&mut Client)->Result<bool,String> {
        let motion=face::motion();
        let dirty=std::mem::take(&mut self.dirty);
        let mut playing=false;
        for (ctx,action) in &self.contexts {
            let moving=motion && self.moving(action);
            playing|=moving;
            if !(moving||dirty) {continue}
            if let Some(face)=self.draw(action,motion) {sdk.image(ctx,&face.png()?)?;}
        }
        // Encore une image après le mouvement, pour se poser sur la valeur exacte.
        self.dirty=playing;
        Ok(playing)
    }
}
fn main(){if let Err(e)=novydeck_sdk::run(Monitor::default()){eprintln!("sysmonitor: {e}");std::process::exit(1)}}
#[cfg(test)] mod tests {use super::*;
 #[test]fn formatting(){assert_eq!(ratio(None),None);assert_eq!(ratio(Some(f64::NAN)),None);assert_eq!(ratio(Some(105.0)),Some(1.0));assert_eq!(cpu_load((2,10),(3,20)),Some(90.0));
    assert_eq!(kelvin_to_celsius(273.15),Some(0.0));assert_eq!(kelvin_to_celsius(398.15),Some(125.0));
    assert_eq!(kelvin_to_celsius(0.0),None);assert_eq!(kelvin_to_celsius(f64::NAN),None);}
 #[test]fn a_lost_sensor_clears_its_curve(){let mut r=Reading::default();for i in 0..100{r.set(Some(i as f32/100.0));}
    assert_eq!(r.history.len(),HISTORY);assert_eq!(r.shown(false),Some(99.0/100.0));r.set(None);assert_eq!(r.shown(false),None);assert!(r.history.is_empty());}
 #[test]fn a_reading_is_exact_before_the_next_one(){let mut r=Reading::default();r.set(Some(0.2));r.set(Some(0.9));
    assert!(GLIDE<PERIOD/2);std::thread::sleep(GLIDE+Duration::from_millis(20));assert!(!r.value.moving());assert_eq!(r.shown(true),Some(0.9));}
 #[test]fn png(){let m=Monitor::default();for action in [CPU,RAM,GPU,TEMP]{assert!(m.draw(action,true).unwrap().png().unwrap().len()>100);}}
 /// Lecture réelle, sur un PC doté d'une carte graphique : cargo test -- --ignored gpu_live
 #[test]#[ignore]fn gpu_live(){
     let gpu=GpuCounters::open().expect("compteurs GPU");
     println!("carte {:X?}",gpu.primary);
     for _ in 0..5 { std::thread::sleep(Duration::from_secs(1)); let start=Instant::now(); let load=gpu.sample(); println!("{load:?} en {:?}",start.elapsed()); assert!(load.is_some()); }
 }
 #[test]fn gpu_engines(){
     let parse=|s|engine_key(s).unwrap();
     let a=parse("\\GPU Engine(pid_1_luid_0x00000000_0x00000001_phys_0_eng_0_engtype_3D)\\Utilization Percentage");
     let b=parse("\\GPU Engine(pid_2_luid_0x00000000_0x00000001_phys_0_eng_0_engtype_3D)\\Utilization Percentage");
     let copy=parse("\\GPU Engine(pid_1_luid_0x00000000_0x00000001_phys_0_eng_1_engtype_Copy)\\Utilization Percentage");
     let other=parse("\\GPU Engine(pid_1_luid_0x00000000_0x00000002_phys_0_eng_0_engtype_3D)\\Utilization Percentage");
     assert_eq!(engine_usage([(&a,35.0),(&b,40.0),(&copy,20.0),(&other,90.0)],(0,1)),Some(75.0));
     assert_eq!(engine_usage([(&a,80.0),(&b,80.0)],(0,1)),Some(100.0));
     assert_eq!(engine_usage([(&other,90.0)],(0,1)),None);
     assert_eq!(engine_usage([(&a,f64::NAN)],(0,1)),None);
 }
}
