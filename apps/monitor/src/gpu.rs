//! Optional device-wide utilization. Never launch a vendor tool per sample.
use libloading::Library;
use std::{ffi::c_void, fs, path::PathBuf};

type Device = *mut c_void;
#[repr(C)]
#[derive(Default)]
struct Utilization {
    gpu: u32,
    memory: u32,
}

struct Nvml {
    count: unsafe extern "C" fn(*mut u32) -> i32,
    device: unsafe extern "C" fn(u32, *mut Device) -> i32,
    rates: unsafe extern "C" fn(Device, *mut Utilization) -> i32,
    shutdown: unsafe extern "C" fn() -> i32,
    _library: Library,
}

impl Nvml {
    fn open() -> Option<Self> {
        // SAFETY: resolve the public Linux NVML ABI. Resolve all symbols before
        // initialization and keep the library loaded until after shutdown.
        unsafe {
            let lib = Library::new("libnvidia-ml.so.1").ok()?;
            let init = *lib
                .get::<unsafe extern "C" fn() -> i32>(b"nvmlInit_v2")
                .ok()?;
            let count = *lib.get(b"nvmlDeviceGetCount_v2").ok()?;
            let device = *lib.get(b"nvmlDeviceGetHandleByIndex_v2").ok()?;
            let rates = *lib.get(b"nvmlDeviceGetUtilizationRates").ok()?;
            let shutdown = *lib.get(b"nvmlShutdown").ok()?;
            if init() != 0 {
                return None;
            }
            Some(Self {
                count,
                device,
                rates,
                shutdown,
                _library: lib,
            })
        }
    }

    fn busiest(&self) -> Option<u32> {
        let mut count = 0;
        // SAFETY: each output has the corresponding NVML type and is read
        // only on success. Device handles are borrowed during initialization.
        unsafe {
            if (self.count)(&mut count) != 0 {
                return None;
            }
            (0..count)
                .filter_map(|index| {
                    let mut device = std::ptr::null_mut();
                    let mut rates = Utilization::default();
                    ((self.device)(index, &mut device) == 0
                        && (self.rates)(device, &mut rates) == 0)
                        .then_some(rates.gpu)
                })
                .max()
        }
    }
}

impl Drop for Nvml {
    fn drop(&mut self) {
        // SAFETY: Nvml owns one successful call to nvmlInit_v2.
        unsafe {
            (self.shutdown)();
        }
    }
}

pub struct Gpu {
    pub model: String,
    files: Vec<PathBuf>,
    nvml: Option<Nvml>,
}

fn single_nvidia_model() -> Option<String> {
    let mut devices = fs::read_dir("/proc/driver/nvidia/gpus").ok()?;
    let path = devices.next()?.ok()?.path().join("information");
    if devices.next().is_some() {
        return None;
    }
    fs::read_to_string(path)
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix("Model:").map(|s| s.trim().to_owned()))
}

impl Gpu {
    pub fn detect() -> Self {
        let mut files = vec![];
        let mut nvidia = false;
        if let Ok(cards) = fs::read_dir("/sys/class/drm") {
            for card in cards.flatten() {
                if card
                    .file_name()
                    .to_string_lossy()
                    .strip_prefix("card")
                    .and_then(|n| n.parse::<u32>().ok())
                    .is_none()
                {
                    continue;
                }
                let device = card.path().join("device");
                let busy = device.join("gpu_busy_percent");
                if busy.exists() {
                    files.push(busy);
                }
                nvidia |=
                    fs::read_to_string(device.join("vendor")).is_ok_and(|s| s.trim() == "0x10de");
            }
        }
        let model = if nvidia && files.is_empty() {
            single_nvidia_model().unwrap_or_default()
        } else {
            String::new()
        };
        Self {
            model,
            files,
            nvml: if nvidia { Nvml::open() } else { None },
        }
    }

    pub fn source(&self) -> &'static str {
        match (self.nvml.is_some(), self.files.is_empty()) {
            (true, true) => "NVIDIA",
            (true, false) => "NVIDIA and DRM",
            (false, _) => "DRM",
        }
    }

    pub fn busiest(&self) -> Option<u32> {
        self.files
            .iter()
            .filter_map(|path| fs::read_to_string(path).ok()?.trim().parse().ok())
            .chain(self.nvml.as_ref().and_then(Nvml::busiest))
            .filter(|&n| n <= 100)
            .max()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_missing_or_invalid_drm_readings() {
        let root = std::env::temp_dir().join(format!("a5os-monitor-gpu-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let gpu = Gpu {
            model: String::new(),
            files: ["card0", "card1", "card2"].map(|p| root.join(p)).into(),
            nvml: None,
        };
        assert_eq!(gpu.busiest(), None);
        fs::write(&gpu.files[0], "45\n").unwrap();
        fs::write(&gpu.files[1], "117\n").unwrap();
        fs::write(&gpu.files[2], "83\n").unwrap();
        assert_eq!(gpu.busiest(), Some(83));
        fs::remove_dir_all(root).unwrap();
    }
}
