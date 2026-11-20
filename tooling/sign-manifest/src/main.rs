//! Command `sign-manifest` — firma y genera las claves del canal de
//! actualizaciones, port de `tooling/sign-manifest/main.go` (P1.3 del backlog
//! de producto). El cliente verifica el par `version|installer_url|sha256`
//! con la clave pública embebida (`estarus::UPDATE_SIGNING_PUB_HEX`), así que
//! quien comprometa el canal no puede sustituir manifest+instalador a la vez.
//!
//! ```text
//! sign-manifest -generate -priv release/keys/update-signing.key [-pub pub.hex]
//! sign-manifest -sign -priv release/keys/update-signing.key -in manifest.json [-out firmado.json]
//! ```
//!
//! El payload que se firma es SIEMPRE `estarus::signed_manifest_payload` — la
//! misma función que el cliente usa para verificar, imposible que diverja.

use std::path::Path;

use ed25519_dalek::{Signature, Signer, SigningKey};

fn load_private_key(path: &str) -> Result<SigningKey, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("no se pudo leer la clave privada ({path}): {e}"))?;
    let seed = hex_decode_seed(raw.trim())?;
    Ok(SigningKey::from_bytes(&seed))
}

/// La semilla ed25519 en hexadecimal (32 bytes).
fn hex_decode_seed(text: &str) -> Result<[u8; 32], String> {
    if text.len() != 64 || !text.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("la clave privada no es una semilla ed25519 hexadecimal válida".to_string());
    }
    let mut seed = [0u8; 32];
    for (index, byte) in seed.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).map_err(|_| {
            "la clave privada no es una semilla ed25519 hexadecimal válida".to_string()
        })?;
    }
    Ok(seed)
}

/// `-generate`: par de claves nuevo; la privada NO se comitea.
fn run_generate(priv_path: &str, pub_path: &str) -> Result<(), String> {
    if priv_path.trim().is_empty() {
        return Err("-generate necesita -priv".to_string());
    }
    let mut seed = [0u8; 32];
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut seed);
    let signing = SigningKey::from_bytes(&seed);
    if let Some(parent) = Path::new(priv_path).parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(priv_path, format!("{}\n", hex_encode(&seed)))
        .map_err(|e| format!("no se pudo escribir la clave privada: {e}"))?;
    println!("Clave privada escrita en {priv_path} (NO se comitea; gitignored)");
    if !pub_path.trim().is_empty() {
        let public = signing.verifying_key().to_bytes();
        std::fs::write(pub_path, format!("{}\n", hex_encode(&public)))
            .map_err(|e| format!("no se pudo escribir la clave pública: {e}"))?;
        println!("Clave pública escrita en {pub_path} (commitear; el cliente la lleva embebida)");
    }
    Ok(())
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// `-sign`: firma el manifest (el BOM que dejan algunos editores se salta
/// igual que el cliente, en `decode_update_manifest`).
fn run_sign(priv_path: &str, in_path: &str, out_path: &str) -> Result<(), String> {
    if priv_path.trim().is_empty() || in_path.trim().is_empty() {
        return Err("-sign necesita -priv y -in".to_string());
    }
    let signing = load_private_key(priv_path)?;
    let raw = std::fs::read(in_path).map_err(|e| format!("no se pudo leer el manifest: {e}"))?;
    let mut manifest = estarus::infra::updates::decode_update_manifest(&raw)?;
    if manifest.version.trim().is_empty() || manifest.sha256.trim().is_empty() {
        return Err("el manifest no trae version/sha256: firma imposible".to_string());
    }
    let signature: Signature = signing.sign(estarus::signed_manifest_payload(&manifest).as_bytes());
    manifest.signature = estarus::base64_encode(&signature.to_bytes());
    let out = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    let target = if out_path.trim().is_empty() || out_path == in_path {
        in_path
    } else {
        out_path
    };
    std::fs::write(target, out).map_err(|e| format!("no se pudo escribir {target}: {e}"))
}

fn main() {
    let mut priv_path = String::new();
    let mut pub_path = String::new();
    let mut input = String::new();
    let mut output = String::new();
    let mut generate = false;
    let mut sign = false;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-priv" => priv_path = args.next().unwrap_or_default(),
            "-pub" => pub_path = args.next().unwrap_or_default(),
            "-in" => input = args.next().unwrap_or_default(),
            "-out" => output = args.next().unwrap_or_default(),
            "-generate" => generate = true,
            "-sign" => sign = true,
            other => {
                eprintln!("flag desconocida: {other}");
                std::process::exit(2);
            }
        }
    }

    let result = if generate {
        run_generate(&priv_path, &pub_path)
    } else if sign {
        run_sign(&priv_path, &input, &output)
    } else {
        Err("usa -generate o -sign".to_string())
    };
    if let Err(err) = result {
        eprintln!("ERROR: {err}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("estarus_sign_{tag}_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn test_seed_valida_y_rechazada() {
        assert!(hex_decode_seed(&"ab".repeat(32)).is_ok());
        assert!(hex_decode_seed("zz").is_err());
        assert!(hex_decode_seed(&"ab".repeat(31)).is_err());
    }

    #[test]
    fn test_generate_y_sign_roundtrip() {
        let dir = temp_dir("roundtrip");
        let priv_path = dir.join("signing.key");
        let pub_path = dir.join("pub.hex");
        run_generate(priv_path.to_str().unwrap(), pub_path.to_str().unwrap()).unwrap();
        assert!(priv_path.exists());
        assert_eq!(std::fs::read_to_string(&pub_path).unwrap().trim().len(), 64);

        let manifest_path = dir.join("manifest.json");
        std::fs::write(
            &manifest_path,
            r#"{"version":"0.2.1","installer_url":"https://x/Estarus-Setup.exe","sha256":"AABB","notes":"n"}"#,
        )
        .unwrap();
        run_sign(
            priv_path.to_str().unwrap(),
            manifest_path.to_str().unwrap(),
            "",
        )
        .unwrap();

        // El cliente (verificación estricta del crate) acepta la firma.
        let raw = std::fs::read(&manifest_path).unwrap();
        let manifest = estarus::infra::updates::decode_update_manifest(&raw).unwrap();
        assert_eq!(manifest.version, "0.2.1");
        // Con la clave pública generada (no la embebida de producción):
        let pub_hex = std::fs::read_to_string(&pub_path).unwrap();
        let pub_bytes = hex_decode_seed(pub_hex.trim()).unwrap();
        let key = ed25519_dalek::VerifyingKey::from_bytes(&pub_bytes).unwrap();
        let sig = estarus::base64_decode(&manifest.signature).unwrap();
        let sig = ed25519_dalek::Signature::from_slice(&sig).unwrap();
        assert!(key
            .verify_strict(estarus::signed_manifest_payload(&manifest).as_bytes(), &sig)
            .is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_sign_sin_version_falla() {
        let dir = temp_dir("sinversion");
        let priv_path = dir.join("signing.key");
        run_generate(priv_path.to_str().unwrap(), "").unwrap();
        let manifest_path = dir.join("manifest.json");
        std::fs::write(
            &manifest_path,
            r#"{"installer_url":"https://x","sha256":"AA"}"#,
        )
        .unwrap();
        let err = run_sign(
            priv_path.to_str().unwrap(),
            manifest_path.to_str().unwrap(),
            "",
        )
        .unwrap_err();
        assert!(err.contains("version/sha256"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
