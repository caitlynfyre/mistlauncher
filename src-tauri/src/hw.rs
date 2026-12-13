//! What this PC has (graphics card, memory, pagefile, Windows), read from Windows when asked.
//! Shown in the Tune tab and in reports; never sent anywhere.

use serde::Serialize;
use std::path::Path;
use windows_sys::Win32::Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW};
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegGetValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_SET_VALUE, REG_SZ, RRF_RT_ANY,
};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Gpu {
    pub name: String,
    /// nvidia | amd | intel | other
    pub vendor: String,
    pub vram_gb: f64,
    pub driver: String,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Hardware {
    /// The card with the most memory comes first.
    pub gpus: Vec<Gpu>,
    pub cpu: String,
    pub threads: usize,
    pub ram_gb: f64,
    /// What Windows can promise beyond RAM.
    pub pagefile_gb: f64,
    pub windows: String,
    /// Hardware-accelerated GPU scheduling; None = Windows doesn't say.
    pub gpu_scheduling: Option<bool>,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn raw(root: HKEY, key: &str, value: &str) -> Option<Vec<u8>> {
    let (k, v) = (wide(key), wide(value));
    let mut buf = vec![0u8; 2048];
    let mut n = buf.len() as u32;
    let r = unsafe { RegGetValueW(root, k.as_ptr(), v.as_ptr(), RRF_RT_ANY, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut n) };
    (r == 0).then(|| {
        buf.truncate(n as usize);
        buf
    })
}

fn text(root: HKEY, key: &str, value: &str) -> Option<String> {
    let b = raw(root, key, value)?;
    let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let s = String::from_utf16_lossy(&w).trim_end_matches('\0').trim().to_string();
    (!s.is_empty()).then_some(s)
}

fn number(root: HKEY, key: &str, value: &str) -> Option<u64> {
    let b = raw(root, key, value)?;
    match b.len() {
        4 => Some(u32::from_le_bytes(b.try_into().ok()?) as u64),
        8 => Some(u64::from_le_bytes(b.try_into().ok()?)),
        _ => None,
    }
}

pub fn vendor_of(name: &str) -> &'static str {
    let n = name.to_lowercase();
    if ["nvidia", "geforce", "quadro", "rtx"].iter().any(|w| n.contains(w)) {
        "nvidia"
    } else if n.contains("amd") || n.contains("radeon") {
        "amd"
    } else if n.contains("intel") {
        "intel"
    } else {
        "other"
    }
}

/// Adapters present now (the registry also keeps cards that were taken out).
fn present() -> Vec<String> {
    let mut out = vec![];
    for i in 0..64 {
        let mut d: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
        d.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
        if unsafe { EnumDisplayDevicesW(std::ptr::null(), i, &mut d, 0) } == 0 {
            break;
        }
        let n = d.DeviceString.iter().position(|&c| c == 0).unwrap_or(d.DeviceString.len());
        out.push(String::from_utf16_lossy(&d.DeviceString[..n]));
    }
    out
}

pub fn detect() -> Hardware {
    let here = present();
    let mut gpus: Vec<Gpu> = vec![];
    for i in 0..32 {
        let key = format!(r"SYSTEM\CurrentControlSet\Control\Class\{{4d36e968-e325-11ce-bfc1-08002be10318}}\{i:04}");
        let Some(name) = text(HKEY_LOCAL_MACHINE, &key, "DriverDesc") else { continue };
        if !here.iter().any(|h| h == &name) || gpus.iter().any(|g| g.name == name) {
            continue;
        }
        let bytes = number(HKEY_LOCAL_MACHINE, &key, "HardwareInformation.qwMemorySize").unwrap_or(0);
        // Virtual monitors register as display adapters too.
        if bytes == 0 && vendor_of(&name) == "other" {
            continue;
        }
        gpus.push(Gpu {
            vendor: vendor_of(&name).into(),
            vram_gb: round1(bytes as f64 / (1u64 << 30) as f64),
            driver: text(HKEY_LOCAL_MACHINE, &key, "DriverVersion").unwrap_or_default(),
            name,
        });
    }
    gpus.sort_by(|a, b| b.vram_gb.total_cmp(&a.vram_gb));

    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    unsafe { GlobalMemoryStatusEx(&mut m) };
    let gb = |b: u64| round1(b as f64 / (1u64 << 30) as f64);

    let nt = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let build: u32 = text(HKEY_LOCAL_MACHINE, nt, "CurrentBuild").and_then(|b| b.parse().ok()).unwrap_or(0);
    Hardware {
        gpus,
        cpu: text(HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString").unwrap_or_default(),
        threads: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0),
        ram_gb: gb(m.ullTotalPhys),
        pagefile_gb: gb(m.ullTotalPageFile.saturating_sub(m.ullTotalPhys)),
        // Windows 11 still calls itself 10 in the registry: the build number tells.
        windows: format!("Windows {} (build {build})", if build >= 22000 { 11 } else { 10 }),
        gpu_scheduling: number(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers", "HwSchMode").map(|v| v == 2),
    }
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// Free space on the drive of `dir`, in GB.
pub fn free_gb(dir: &Path) -> Option<f64> {
    let d = dir.ancestors().find(|p| p.is_dir())?;
    let mut free = 0u64;
    let ok = unsafe { GetDiskFreeSpaceExW(wide(&d.to_string_lossy()).as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then(|| free as f64 / 1e9)
}

const GPU_PREF: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";

/// Windows' own per-app graphics choice (Settings, Display, Graphics): is this exe set to the fast card?
pub fn prefers_fast_gpu(exe: &Path) -> bool {
    text(HKEY_CURRENT_USER, GPU_PREF, &exe.to_string_lossy()).is_some_and(|v| v.contains("GpuPreference=2"))
}

pub fn set_fast_gpu(exe: &Path, on: bool) -> Result<(), String> {
    let mut k: HKEY = std::ptr::null_mut();
    let name = wide(&exe.to_string_lossy());
    let key = wide(GPU_PREF);
    unsafe {
        let r = RegCreateKeyExW(HKEY_CURRENT_USER, key.as_ptr(), 0, std::ptr::null(), 0, KEY_SET_VALUE, std::ptr::null(), &mut k, std::ptr::null_mut());
        if r != 0 {
            return Err(format!("Windows refused the setting (error {r})"));
        }
        let r = if on {
            let v = wide("GpuPreference=2;");
            RegSetValueExW(k, name.as_ptr(), 0, REG_SZ, v.as_ptr().cast(), (v.len() * 2) as u32)
        } else {
            match RegDeleteValueW(k, name.as_ptr()) {
                2 => 0, // was not set
                r => r,
            }
        };
        RegCloseKey(k);
        if r == 0 { Ok(()) } else { Err(format!("Windows refused the setting (error {r})")) }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_this_pc() {
        let h = super::detect();
        assert!(h.ram_gb > 1.0 && h.threads > 0 && h.windows.contains("build"), "{h:?}");
        assert_eq!(super::vendor_of("AMD Radeon RX 7800 XT"), "amd");
        assert_eq!(super::vendor_of("NVIDIA GeForce RTX 4070"), "nvidia");
        assert_eq!(super::vendor_of("Intel(R) Arc(TM) A770 Graphics"), "intel");
    }
}
