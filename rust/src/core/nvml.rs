//! Zero-dependency dynamic NVML (`libnvidia-ml.so.1`) loader via `libc::dlopen`.
//!
//! Avoids spawning `nvidia-smi` every second (big CPU & latency reduction) while
//! keeping full compatibility on Intel/AMD-only machines where NVML is absent.

use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_uint, c_void};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::core::gpu::shorten_gpu_name;
use crate::models::GpuInfo;

type NvmlReturn = c_int;
type NvmlDevice = *mut c_void;

#[repr(C)]
#[derive(Default)]
struct NvmlUtilization {
    gpu: c_uint,
    memory: c_uint,
}

#[repr(C)]
#[derive(Default)]
struct NvmlMemory {
    total: u64,
    free: u64,
    used: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlProcessInfo {
    pid: c_uint,
    used_gpu_memory: u64,
    gpu_instance_id: c_uint,
    compute_instance_id: c_uint,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlProcessUtilizationSample {
    pid: c_uint,
    time_stamp: u64,
    sm_util: c_uint,
    mem_util: c_uint,
    enc_util: c_uint,
    dec_util: c_uint,
}

const NVML_SUCCESS: NvmlReturn = 0;
const NVML_ERROR_INSUFFICIENT_SIZE: NvmlReturn = 7;
const NVML_TEMPERATURE_GPU: c_int = 0;
const NVML_CLOCK_GRAPHICS: c_int = 0;
const NVML_CLOCK_SM: c_int = 1;

type FnInit = unsafe extern "C" fn() -> NvmlReturn;
type FnShutdown = unsafe extern "C" fn() -> NvmlReturn;
type FnDeviceGetCount = unsafe extern "C" fn(*mut c_uint) -> NvmlReturn;
type FnDeviceGetHandleByIndex = unsafe extern "C" fn(c_uint, *mut NvmlDevice) -> NvmlReturn;
type FnDeviceGetName = unsafe extern "C" fn(NvmlDevice, *mut c_char, c_uint) -> NvmlReturn;
type FnDeviceGetUtilizationRates = unsafe extern "C" fn(NvmlDevice, *mut NvmlUtilization) -> NvmlReturn;
type FnDeviceGetMemoryInfo = unsafe extern "C" fn(NvmlDevice, *mut NvmlMemory) -> NvmlReturn;
type FnDeviceGetTemperature = unsafe extern "C" fn(NvmlDevice, c_int, *mut c_uint) -> NvmlReturn;
type FnDeviceGetPowerUsage = unsafe extern "C" fn(NvmlDevice, *mut c_uint) -> NvmlReturn;
type FnDeviceGetClockInfo = unsafe extern "C" fn(NvmlDevice, c_int, *mut c_uint) -> NvmlReturn;
type FnDeviceGetMaxClockInfo = unsafe extern "C" fn(NvmlDevice, c_int, *mut c_uint) -> NvmlReturn;
type FnDeviceGetRunningProcs =
    unsafe extern "C" fn(NvmlDevice, *mut c_uint, *mut NvmlProcessInfo) -> NvmlReturn;
type FnDeviceGetProcessUtil = unsafe extern "C" fn(
    NvmlDevice,
    *mut NvmlProcessUtilizationSample,
    *mut c_uint,
    u64,
) -> NvmlReturn;

pub struct NvmlClient {
    lib: *mut c_void,
    fn_shutdown: Option<FnShutdown>,
    fn_get_count: FnDeviceGetCount,
    fn_get_handle: FnDeviceGetHandleByIndex,
    fn_get_name: FnDeviceGetName,
    fn_get_util: FnDeviceGetUtilizationRates,
    fn_get_mem: FnDeviceGetMemoryInfo,
    fn_get_temp: FnDeviceGetTemperature,
    fn_get_power: Option<FnDeviceGetPowerUsage>,
    fn_get_clock: Option<FnDeviceGetClockInfo>,
    fn_get_max_clock: Option<FnDeviceGetMaxClockInfo>,
    fn_get_gfx_procs: Option<FnDeviceGetRunningProcs>,
    fn_get_compute_procs: Option<FnDeviceGetRunningProcs>,
    fn_get_proc_util: Option<FnDeviceGetProcessUtil>,
    last_ts: AtomicU64,
}

// SAFETY: NVML handles calls safely across threads after nvmlInit_v2.
unsafe impl Send for NvmlClient {}

unsafe fn load_sym<T: Copy>(lib: *mut c_void, name: &str) -> Option<T> {
    let cname = CString::new(name).ok()?;
    let ptr = libc::dlsym(lib, cname.as_ptr());
    if ptr.is_null() {
        None
    } else {
        Some(std::mem::transmute_copy(&ptr))
    }
}

impl NvmlClient {
    pub fn open() -> Option<Self> {
        unsafe {
            let soname = CString::new("libnvidia-ml.so.1").ok()?;
            let lib = libc::dlopen(soname.as_ptr(), libc::RTLD_LAZY);
            if lib.is_null() {
                return None;
            }
            let fn_init: FnInit = load_sym(lib, "nvmlInit_v2")
                .or_else(|| load_sym(lib, "nvmlInit"))?;
            if fn_init() != NVML_SUCCESS {
                libc::dlclose(lib);
                return None;
            }
            let fn_shutdown: Option<FnShutdown> = load_sym(lib, "nvmlShutdown");
            let fn_get_count: FnDeviceGetCount = load_sym(lib, "nvmlDeviceGetCount_v2")
                .or_else(|| load_sym(lib, "nvmlDeviceGetCount"))?;
            let fn_get_handle: FnDeviceGetHandleByIndex =
                load_sym(lib, "nvmlDeviceGetHandleByIndex_v2")
                    .or_else(|| load_sym(lib, "nvmlDeviceGetHandleByIndex"))?;
            let fn_get_name: FnDeviceGetName = load_sym(lib, "nvmlDeviceGetName")?;
            let fn_get_util: FnDeviceGetUtilizationRates =
                load_sym(lib, "nvmlDeviceGetUtilizationRates")?;
            let fn_get_mem: FnDeviceGetMemoryInfo = load_sym(lib, "nvmlDeviceGetMemoryInfo")?;
            let fn_get_temp: FnDeviceGetTemperature = load_sym(lib, "nvmlDeviceGetTemperature")?;
            let fn_get_power: Option<FnDeviceGetPowerUsage> =
                load_sym(lib, "nvmlDeviceGetPowerUsage");
            let fn_get_clock: Option<FnDeviceGetClockInfo> =
                load_sym(lib, "nvmlDeviceGetClockInfo");
            let fn_get_max_clock: Option<FnDeviceGetMaxClockInfo> =
                load_sym(lib, "nvmlDeviceGetMaxClockInfo");
            let fn_get_gfx_procs: Option<FnDeviceGetRunningProcs> =
                load_sym(lib, "nvmlDeviceGetGraphicsRunningProcesses_v3")
                    .or_else(|| load_sym(lib, "nvmlDeviceGetGraphicsRunningProcesses_v2"));
            let fn_get_compute_procs: Option<FnDeviceGetRunningProcs> =
                load_sym(lib, "nvmlDeviceGetComputeRunningProcesses_v3")
                    .or_else(|| load_sym(lib, "nvmlDeviceGetComputeRunningProcesses_v2"));
            let fn_get_proc_util: Option<FnDeviceGetProcessUtil> =
                load_sym(lib, "nvmlDeviceGetProcessUtilization");

            Some(Self {
                lib,
                fn_shutdown,
                fn_get_count,
                fn_get_handle,
                fn_get_name,
                fn_get_util,
                fn_get_mem,
                fn_get_temp,
                fn_get_power,
                fn_get_clock,
                fn_get_max_clock,
                fn_get_gfx_procs,
                fn_get_compute_procs,
                fn_get_proc_util,
                last_ts: AtomicU64::new(0),
            })
        }
    }

    pub fn query_gpus(&self) -> Vec<GpuInfo> {
        let mut gpus = Vec::new();
        unsafe {
            let mut count: c_uint = 0;
            if (self.fn_get_count)(&mut count) != NVML_SUCCESS {
                return gpus;
            }
            for i in 0..count {
                let mut dev: NvmlDevice = std::ptr::null_mut();
                if (self.fn_get_handle)(i, &mut dev) != NVML_SUCCESS {
                    continue;
                }
                let mut name_buf = [0 as c_char; 96];
                let name = if (self.fn_get_name)(dev, name_buf.as_mut_ptr(), 96) == NVML_SUCCESS {
                    CStr::from_ptr(name_buf.as_ptr())
                        .to_string_lossy()
                        .to_string()
                } else {
                    format!("NVIDIA GPU {i}")
                };

                let mut util = NvmlUtilization::default();
                let utilization_percent = if (self.fn_get_util)(dev, &mut util) == NVML_SUCCESS {
                    Some(util.gpu as f64)
                } else {
                    None
                };

                let mut mem = NvmlMemory::default();
                let (memory_used_bytes, memory_total_bytes) =
                    if (self.fn_get_mem)(dev, &mut mem) == NVML_SUCCESS {
                        (Some(mem.used), Some(mem.total))
                    } else {
                        (None, None)
                    };

                let mut temp: c_uint = 0;
                let temperature_c =
                    if (self.fn_get_temp)(dev, NVML_TEMPERATURE_GPU, &mut temp) == NVML_SUCCESS {
                        Some(temp as f64)
                    } else {
                        None
                    };

                let power_watts = self.fn_get_power.and_then(|f| {
                    let mut mw: c_uint = 0;
                    if f(dev, &mut mw) == NVML_SUCCESS {
                        Some(mw as f64 / 1000.0)
                    } else {
                        None
                    }
                });

                let clock_mhz = self.fn_get_clock.and_then(|f| {
                    let mut mhz: c_uint = 0;
                    if f(dev, NVML_CLOCK_GRAPHICS, &mut mhz) == NVML_SUCCESS
                        || f(dev, NVML_CLOCK_SM, &mut mhz) == NVML_SUCCESS
                    {
                        Some(mhz)
                    } else {
                        None
                    }
                });

                let clock_max_mhz = self.fn_get_max_clock.and_then(|f| {
                    let mut mhz: c_uint = 0;
                    if f(dev, NVML_CLOCK_GRAPHICS, &mut mhz) == NVML_SUCCESS {
                        Some(mhz)
                    } else {
                        None
                    }
                });

                gpus.push(GpuInfo {
                    id: format!("nvidia:{i}"),
                    short_name: shorten_gpu_name(&name, "nvidia"),
                    name,
                    vendor: "nvidia".into(),
                    driver: "nvidia".into(),
                    utilization_percent,
                    util_is_estimated: false,
                    memory_used_bytes,
                    memory_total_bytes,
                    temperature_c,
                    power_watts,
                    clock_mhz,
                    clock_max_mhz,
                    note: "Source: NVML direct (zero-spawn)".into(),
                });
            }
        }
        gpus
    }

    /// Zero-spawn per-process NVIDIA GPU utilization & VRAM map: {pid: (util_pct, vram_bytes)}.
    pub fn query_process_gpu(&self) -> HashMap<i32, (f64, Option<u64>, String)> {
        let mut out: HashMap<i32, (f64, Option<u64>, String)> = HashMap::new();
        let prev_ts = self.last_ts.load(Ordering::Relaxed);
        let mut newest_ts = prev_ts;

        unsafe {
            let mut count: c_uint = 0;
            if (self.fn_get_count)(&mut count) != NVML_SUCCESS {
                return out;
            }
            for i in 0..count {
                let mut dev: NvmlDevice = std::ptr::null_mut();
                if (self.fn_get_handle)(i, &mut dev) != NVML_SUCCESS {
                    continue;
                }
                // 1. Running graphics + compute processes (VRAM per PID)
                for getter in [self.fn_get_gfx_procs, self.fn_get_compute_procs]
                    .into_iter()
                    .flatten()
                {
                    let mut n: c_uint = 64;
                    let mut buf = vec![NvmlProcessInfo::default(); n as usize];
                    let rc = getter(dev, &mut n, buf.as_mut_ptr());
                    if rc == NVML_SUCCESS || rc == NVML_ERROR_INSUFFICIENT_SIZE {
                        let take = (n as usize).min(buf.len());
                        for info in &buf[..take] {
                            let pid = info.pid as i32;
                            if pid <= 0 {
                                continue;
                            }
                            let mem = if info.used_gpu_memory != u64::MAX
                                && info.used_gpu_memory > 0
                            {
                                Some(info.used_gpu_memory)
                            } else {
                                None
                            };
                            out.entry(pid)
                                .and_modify(|e| {
                                    e.1 = match (e.1, mem) {
                                        (Some(a), Some(b)) => Some(a + b),
                                        (Some(a), None) => Some(a),
                                        (None, Some(b)) => Some(b),
                                        (None, None) => None,
                                    };
                                })
                                .or_insert((0.0, mem, "NVIDIA".to_string()));
                        }
                    }
                }
                // 2. Per-process utilization (SM / Mem / Enc / Dec)
                if let Some(get_util) = self.fn_get_proc_util {
                    let mut n: c_uint = 64;
                    let mut samples = vec![NvmlProcessUtilizationSample::default(); n as usize];
                    let rc = get_util(dev, samples.as_mut_ptr(), &mut n, prev_ts);
                    if rc == NVML_SUCCESS || rc == NVML_ERROR_INSUFFICIENT_SIZE {
                        let take = (n as usize).min(samples.len());
                        for s in &samples[..take] {
                            let pid = s.pid as i32;
                            if pid <= 0 {
                                continue;
                            }
                            if s.time_stamp > newest_ts {
                                newest_ts = s.time_stamp;
                            }
                            let u = s
                                .sm_util
                                .max(s.mem_util)
                                .max(s.enc_util)
                                .max(s.dec_util)
                                .min(100) as f64;
                            out.entry(pid)
                                .and_modify(|e| e.0 = e.0.max(u))
                                .or_insert((u, None, "NVIDIA".to_string()));
                        }
                    }
                }
            }
        }
        if newest_ts > prev_ts {
            self.last_ts.store(newest_ts, Ordering::Relaxed);
        }
        out
    }
}

impl Drop for NvmlClient {
    fn drop(&mut self) {
        unsafe {
            if let Some(shutdown) = self.fn_shutdown {
                let _ = shutdown();
            }
            if !self.lib.is_null() {
                libc::dlclose(self.lib);
            }
        }
    }
}
