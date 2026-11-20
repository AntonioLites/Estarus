//! Paquete `infra` del service, port 1:1 de `Estarus/internal/estarus/infra`.
//!
//! Lógica pura d'infraestructura: asientu, automatizaciones, derechos,
//! GitHub, papelera, cron de 5 campos y usu. Les pruebes van nos ficheros
//! `*_test` dende los `*_test.go` de Go.

pub mod account;
pub mod automations;
pub mod entitlements;
pub mod github;
pub mod recycle_bin;
pub mod scheduler_cron;
pub mod telemetry;
pub mod updates;
pub mod usage;
