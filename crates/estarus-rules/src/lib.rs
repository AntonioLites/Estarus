//! `estarus-rules` — tipos y reglas puras, port 1:1 de
//! `Estarus/internal/estaruscore/rules`.
//!
//! Sin dependencias de UI: los tipos del manifiesto de updates, los pasos del
//! agente y los helpers de texto. Los `*_test.go` homónimos se espejan abajo
//! como `#[cfg(test)]`.

/// Versión de la línea Rust (= paridad con la 0.1.173 de Go).
pub const APP_VERSION: &str = "0.2.0";
