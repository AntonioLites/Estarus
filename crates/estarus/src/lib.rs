//! `estarus` — service App + stores, port de `Estarus/internal/estarus`.
//!
//! F0: esquema y el manifiestu d'updates (paridá exacta col `infra/updates.go`
//! de Go: mesmu payload canónicu y mesma clave pública).

pub const APP_VERSION: &str = "0.2.0";

pub mod agent;
pub mod infra;
pub mod stores;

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

/// El manifiestu del canal (paridá con `infra::UpdateManifest`). Los campos
/// son toos con default pa calcar la tolerancia de `json.Unmarshal` de Go.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct UpdateManifest {
    #[serde(default)]
    pub version: String,
    #[serde(default, rename = "installer_url")]
    pub installer_url: String,
    #[serde(default, rename = "sha256")]
    pub sha256: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub signature: String,
}

/// Reconstrúi'l testu que cubre la firma: la única definición, como en Go.
pub fn signed_manifest_payload(m: &UpdateManifest) -> String {
    format!(
        "estarus-update-v1|{}|{}|{}",
        m.version.trim(),
        m.installer_url.trim(),
        m.sha256.trim().to_lowercase()
    )
}

/// Clave pública del canal (mesmu hex que `infra/update_signing.pub`).
pub const UPDATE_SIGNING_PUB_HEX: &str =
    "8188cd6c365aa178adc9da18067c581524c57fcee52197dc93d0fa1dd855c80c";

/// Comprueba la firma ed25519 del manifiestu.
pub fn verify_update_manifest_signature(m: &UpdateManifest) -> Result<bool, String> {
    let pub_bytes = hex::decode(UPDATE_SIGNING_PUB_HEX.trim())
        .map_err(|e| format!("clave pública inválida: {e}"))?;
    if pub_bytes.len() != 32 {
        return Err("la clave pública del canal de updates nun ye válida".into());
    }
    let pub_arr: [u8; 32] = pub_bytes
        .as_slice()
        .try_into()
        .map_err(|_| "la clave pública del canal de updates nun ye válida".to_string())?;
    let sig_bytes =
        base64_decode(&m.signature).ok_or("el manifiestu d'actualización nun ta firmáu")?;
    let pub_key = ed25519_dalek::VerifyingKey::from_bytes(&pub_arr)
        .map_err(|e| format!("clave pública inválida: {e}"))?;
    let sig = ed25519_dalek::Signature::from_slice(&sig_bytes)
        .map_err(|_| "firma illegible".to_string())?;
    let payload = signed_manifest_payload(m);
    Ok(pub_key.verify_strict(payload.as_bytes(), &sig).is_ok())
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_canonicu() {
        let m = UpdateManifest {
            version: "0.2.0".into(),
            installer_url: "https://x/Estarus-Setup.exe".into(),
            sha256: "A27E24".into(),
            notes: String::new(),
            signature: String::new(),
        };
        assert_eq!(
            signed_manifest_payload(&m),
            "estarus-update-v1|0.2.0|https://x/Estarus-Setup.exe|a27e24"
        );
    }

    #[test]
    fn firma_valida_del_manifest_publicau() {
        // manifest real de 0.1.172 verificáu na sesión previa
        let m = UpdateManifest {
            version: "0.1.172".into(),
            installer_url: "https://github.com/AntonioLites/Estarus-releases/releases/download/v0.1.172/Estarus-Setup.exe".into(),
            sha256: "a27e24a45c98010a1c7fc9414ab26e0920f40b796ec851dcfc029b3213937ed5".into(),
            notes: "Estarus v0.1.172".into(),
            signature: "7JzW5yJpswleoJWVqMiAJv3UmtGdUUMcSw6L1JBj7SOx3XgeTd7T5qD0QMfDxfMtnwE17bBpR+CYubOSyPWNCA==".into(),
        };
        assert!(verify_update_manifest_signature(&m).unwrap());
    }

    #[test]
    fn firma_manipulada_falla() {
        let mut m = UpdateManifest {
            version: "0.1.172".into(),
            installer_url: "https://github.com/AntonioLites/Estarus-releases/releases/download/v0.1.172/Estarus-Setup.exe".into(),
            sha256: "a27e24a45c98010a1c7fc9414ab26e0920f40b796ec851dcfc029b3213937ed5".into(),
            notes: String::new(),
            signature: "7JzW5yJpswleoJWVqMiAJv3UmtGdUUMcSw6L1JBj7SOx3XgeTd7T5qD0QMfDxfMtnwE17bBpR+CYubOSyPWNCA==".into(),
        };
        m.sha256 = "0000000000000000000000000000000000000000000000000000000000000000".into();
        assert!(!verify_update_manifest_signature(&m).unwrap());
    }

    #[test]
    fn ensin_firma_devuelvi_erru() {
        let m = UpdateManifest::default();
        assert!(verify_update_manifest_signature(&m).is_err());
    }
}
