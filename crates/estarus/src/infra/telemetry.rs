//! La telemetría del equipo para el monitor, port de la parte del
//! `runtime.Snapshot()` del Go que no depende del motor: RAM del sistema via
//! `GlobalMemoryStatusEx` y GPU via `nvidia-smi` cuando existe.

use serde::{Deserialize, Serialize};

/// El bloque de telemetría que pinta el monitor (`SystemResources` parcial).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SystemTelemetry {
    #[serde(rename = "ram_total_mib")]
    pub ram_total_mib: i64,
    #[serde(rename = "ram_free_mib")]
    pub ram_free_mib: i64,
    #[serde(rename = "ram_used_mib")]
    pub ram_used_mib: i64,
    #[serde(rename = "gpu_name")]
    pub gpu_name: String,
    #[serde(rename = "vram_total_mib")]
    pub vram_total_mib: i64,
    #[serde(rename = "vram_used_mib")]
    pub vram_used_mib: i64,
    #[serde(rename = "gpu_utilization")]
    pub gpu_utilization: i64,
    #[serde(rename = "temperature_c")]
    pub temperature_c: i64,
    pub message: String,
}

/// RAM del sistema en MiB (total, disponible) via `GlobalMemoryStatusEx`.
pub fn system_ram_mib() -> (i64, i64) {
    #[cfg(target_os = "windows")]
    {
        #[repr(C)]
        struct MemoryStatusEx {
            dw_length: u32,
            dw_memory_load: u32,
            ull_total_phys: u64,
            ull_avail_phys: u64,
            ull_total_page_file: u64,
            ull_avail_page_file: u64,
            ull_total_virtual: u64,
            ull_avail_virtual: u64,
            ull_avail_extended_virtual: u64,
        }
        extern "system" {
            #[link_name = "GlobalMemoryStatusEx"]
            fn global_memory_status_ex(buffer: *mut MemoryStatusEx) -> i32;
        }
        let mut status = MemoryStatusEx {
            dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
            dw_memory_load: 0,
            ull_total_phys: 0,
            ull_avail_phys: 0,
            ull_total_page_file: 0,
            ull_avail_page_file: 0,
            ull_total_virtual: 0,
            ull_avail_virtual: 0,
            ull_avail_extended_virtual: 0,
        };
        let ok = unsafe { global_memory_status_ex(&mut status) };
        if ok == 0 {
            return (0, 0);
        }
        const MIB: u64 = 1024 * 1024;
        (
            (status.ull_total_phys / MIB) as i64,
            (status.ull_avail_phys / MIB) as i64,
        )
    }
    #[cfg(not(target_os = "windows"))]
    {
        // /proc/meminfo en Unix: MemTotal y MemAvailable en kB.
        let Ok(raw) = std::fs::read_to_string("/proc/meminfo") else {
            return (0, 0);
        };
        let mut total = 0i64;
        let mut available = 0i64;
        for line in raw.lines() {
            let mut parts = line.split(':');
            match (parts.next(), parts.next()) {
                (Some("MemTotal"), Some(v)) => {
                    total = v.trim().trim_end_matches(" kB").parse().unwrap_or(0) / 1024;
                }
                (Some("MemAvailable"), Some(v)) => {
                    available = v.trim().trim_end_matches(" kB").parse().unwrap_or(0) / 1024;
                }
                _ => {}
            }
        }
        (total, available)
    }
}

/// La GPU vía `nvidia-smi` (CSV sin cabecera). Vacío si no hay NVIDIA.
pub fn gpu_snapshot() -> (String, i64, i64, i64, i64) {
    let mut cmd = std::process::Command::new("nvidia-smi");
    cmd.args([
        "--query-gpu=name,memory.total,memory.used,utilization.gpu,temperature.gpu",
        "--format=csv,noheader,nounits",
    ]);
    crate::agent::native_tools::apply_hide_window(&mut cmd);
    let Ok(output) = cmd.output() else {
        return (String::new(), 0, 0, 0, 0);
    };
    if !output.status.success() {
        return (String::new(), 0, 0, 0, 0);
    }
    let raw = String::from_utf8_lossy(&output.stdout);
    let first = raw.lines().next().unwrap_or("").trim().to_string();
    let fields: Vec<&str> = first.split(',').map(|s| s.trim()).collect();
    if fields.len() < 5 {
        return (String::new(), 0, 0, 0, 0);
    }
    let parse = |v: &str| v.trim().parse::<i64>().unwrap_or(0);
    (
        fields[0].to_string(),
        parse(fields[1]),
        parse(fields[2]),
        parse(fields[3]),
        parse(fields[4]),
    )
}

/// El snapshot completo para el monitor.
pub fn snapshot() -> SystemTelemetry {
    let (ram_total, ram_free) = system_ram_mib();
    let (gpu_name, vram_total, vram_used, utilization, temperature) = gpu_snapshot();
    SystemTelemetry {
        ram_total_mib: ram_total,
        ram_free_mib: ram_free,
        ram_used_mib: (ram_total - ram_free).max(0),
        gpu_name,
        vram_total_mib: vram_total,
        vram_used_mib: vram_used,
        gpu_utilization: utilization,
        temperature_c: temperature,
        message: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ram_sanity() {
        let (total, free) = system_ram_mib();
        // Una máquina real reporta valores positivos; el CI puede dar 0.
        if total > 0 {
            assert!(free <= total, "la RAM libre no puede superar la total");
            assert!(total > 512, "una máquina real tiene al menos 512 MiB");
        }
    }

    #[test]
    fn test_snapshot_no_pánico() {
        let snap = snapshot();
        assert!(snap.ram_used_mib >= 0);
    }
}
