//! `estarus` — service App + stores, port de `Estarus/internal/estarus` a
//! Rust/Tauri.

pub const APP_VERSION: &str = "0.2.2";

pub mod agent;
pub mod infra;
pub mod stores;

/// Codifica a base64 estándar (para los data-URL de las capturas).
pub fn base64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    let mut i = 0;
    while i + 2 < data.len() {
        let n = ((data[i] as u32) << 16) | ((data[i + 1] as u32) << 8) | data[i + 2] as u32;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(T[((n >> 6) & 63) as usize] as char);
        out.push(T[(n & 63) as usize] as char);
        i += 3;
    }
    match data.len() - i {
        1 => {
            let n = (data[i] as u32) << 16;
            out.push(T[((n >> 18) & 63) as usize] as char);
            out.push(T[((n >> 12) & 63) as usize] as char);
            out.push_str("==");
        }
        2 => {
            let n = ((data[i] as u32) << 16) | ((data[i + 1] as u32) << 8);
            out.push(T[((n >> 18) & 63) as usize] as char);
            out.push(T[((n >> 12) & 63) as usize] as char);
            out.push(T[((n >> 6) & 63) as usize] as char);
            out.push('=');
        }
        _ => {}
    }
    out
}

pub fn base64_decode(s: &str) -> Option<Vec<u8>> {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let s = s.trim();
    if s.is_empty() {
        return Some(Vec::new());
    }
    let mut vals: Vec<u8> = Vec::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b == b'=' {
            break;
        }
        let i = T.iter().position(|&c| c == b)?;
        vals.push(i as u8);
    }
    let mut out = Vec::new();
    let mut acc: u32 = 0;
    let mut bits = 0;
    for v in vals {
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
}

/// Soporte común de los tests espejados (t.TempDir() de Go).
#[cfg(test)]
pub mod tests_support {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Mutex;

    static SEQ: AtomicU32 = AtomicU32::new(0);

    /// Lock global para los tests que tocan APPDATA/variables de entorno.
    pub fn env_lock() -> std::sync::MutexGuard<'static, ()> {
        static ENV_LOCK: Mutex<()> = Mutex::new(());
        ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn temp_dir(tag: &str) -> String {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("estarus_{}_{}_{}", tag, n, std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        dir.to_string_lossy().to_string()
    }
}
