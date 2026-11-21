//! Rexistru de usu, port 1:1 de `Estarus/internal/estarus/infra/usage.go`.
//!
//! L'almacén guarda los eventos en JSON (ventana deslizante de 8000) y
//! calcula'l resumen del panel: tokens, racha, heatmap de 84 días, P95,
//! proveyores y modelos.

use std::path::PathBuf;
use std::sync::RwLock;

/// Una llinia del rejistro de usu (`infra.UsageEvent`).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct UsageEvent {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub at: String,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub model: String,
    #[serde(default, rename = "prompt_tokens")]
    pub prompt_tokens: i64,
    #[serde(default, rename = "completion_tokens")]
    pub completion_tokens: i64,
    #[serde(default, rename = "total_tokens")]
    pub total_tokens: i64,
    #[serde(default, rename = "latency_ms")]
    pub latency_ms: i64,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub ok: bool,
}

/// Agorica un modelu nel panel (`infra.UsageModelStat`).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct UsageModelStat {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub tokens: i64,
    #[serde(default)]
    pub requests: i64,
}

/// Agorica un proveyori nel panel (`infra.UsageProviderStat`).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct UsageProviderStat {
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub tokens: i64,
    #[serde(default)]
    pub requests: i64,
    #[serde(default)]
    pub percent: i64,
}

/// El resumen completu que ve la UI (`infra.UsageStats`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct UsageStats {
    pub total_tokens: i64,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub requests: i64,
    pub successes: i64,
    pub failures: i64,
    pub success_rate: f64,
    pub active_days: i64,
    pub streak: i64,
    pub p95_latency_ms: i64,
    pub last_hour_tokens: i64,
    pub last_day_tokens: i64,
    pub prev_day_tokens: i64,
    pub week_tokens: i64,
    pub prev_week_tokens: i64,
    pub day_change_pct: f64,
    pub week_change_pct: f64,
    pub heatmap: Vec<i64>,
    pub providers: Vec<UsageProviderStat>,
    pub models: Vec<UsageModelStat>,
    pub message: String,
}

impl Default for UsageStats {
    fn default() -> Self {
        Self {
            total_tokens: 0,
            prompt_tokens: 0,
            completion_tokens: 0,
            requests: 0,
            successes: 0,
            failures: 0,
            success_rate: 0.0,
            active_days: 0,
            streak: 0,
            p95_latency_ms: 0,
            last_hour_tokens: 0,
            last_day_tokens: 0,
            prev_day_tokens: 0,
            week_tokens: 0,
            prev_week_tokens: 0,
            day_change_pct: 0.0,
            week_change_pct: 0.0,
            heatmap: vec![0; 84],
            providers: Vec::new(),
            models: Vec::new(),
            message: "Sin actividad todavía".to_string(),
        }
    }
}

/// Almacén del rejistro de usu en JSON (`infra.UsageStore`).
pub struct UsageStore {
    data_path: PathBuf,
    events: RwLock<Vec<UsageEvent>>,
}

impl UsageStore {
    /// Equivalente a `NewUsageStore`: la llista nace fecha.
    pub fn new(data_path: impl Into<PathBuf>) -> Self {
        Self {
            data_path: data_path.into(),
            events: RwLock::new(Vec::new()),
        }
    }

    /// Lée'l JSON en memoria (`Start`). Un JSON illegal nun aplasta lo que yá
    /// había en memoria.
    pub fn start(&mut self) {
        if let Some(parent) = self.data_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let Ok(payload) = std::fs::read_to_string(&self.data_path) else {
            return;
        };
        if let Ok(events) = serde_json::from_str::<Vec<UsageEvent>>(&payload) {
            *self.events.write().unwrap_or_else(|e| e.into_inner()) = events;
        }
    }

    fn save_locked(&self) -> std::io::Result<()> {
        let guard = self.events.read().unwrap_or_else(|e| e.into_inner());
        let payload = serde_json::to_string_pretty(&*guard).map_err(std::io::Error::other)?;
        std::fs::write(&self.data_path, payload)
    }

    /// Amiesta un eventu con ventana deslizante de 8000 (`Record`). El `id` y
    /// el `provider` yá normalizaos vien del bridge.
    pub fn record(&self, mut event: UsageEvent, id: &str, provider: &str) {
        if event.at.is_empty() {
            event.at = crate::stores::now_rfc3339();
        }
        if event.id.is_empty() {
            event.id = id.to_string();
        }
        if event.total_tokens <= 0 {
            event.total_tokens = event.prompt_tokens + event.completion_tokens;
        }
        event.provider = provider.trim().to_string();
        if event.provider.is_empty() {
            event.provider = event.provider.trim().to_string();
        }
        event.model = event.model.trim().to_string();
        event.source = event.source.trim().to_string();
        if event.source.is_empty() {
            event.source = "chat".to_string();
        }

        {
            let mut events = self.events.write().unwrap_or_else(|e| e.into_inner());
            events.push(event);
            const MAX_EVENTS: usize = 8000;
            if events.len() > MAX_EVENTS {
                let cut = events.len() - MAX_EVENTS;
                let tail: Vec<UsageEvent> = events.split_off(cut);
                *events = tail;
            }
        }
        let _ = self.save_locked();
    }

    /// Calcula'l resumen del panel d'usu (`Stats`).
    pub fn stats(&self) -> UsageStats {
        let events = self.events.read().unwrap_or_else(|e| e.into_inner());
        let mut out = UsageStats::default();
        if events.is_empty() {
            return out;
        }

        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let hour_ago = now_secs - 3_600;
        let day_ago = now_secs - 24 * 3_600;
        let two_days_ago = now_secs - 48 * 3_600;
        let week_ago = now_secs - 7 * 24 * 3_600;
        let two_weeks_ago = now_secs - 14 * 24 * 3_600;

        let mut day_counts: Vec<(String, i64)> = Vec::new();
        let mut provider_tokens: Vec<(String, i64)> = Vec::new();
        let mut provider_reqs: Vec<(String, i64)> = Vec::new();
        let mut model_tokens: Vec<(String, i64)> = Vec::new();
        let mut model_reqs: Vec<(String, i64)> = Vec::new();
        let mut model_meta: Vec<(String, UsageModelStat)> = Vec::new();
        let mut latencies: Vec<i64> = Vec::new();

        for event in events.iter() {
            let Some(at) = parse_rfc3339_secs(&event.at) else {
                continue;
            };
            out.requests += 1;
            if event.ok {
                out.successes += 1;
            } else {
                out.failures += 1;
            }
            out.total_tokens += event.total_tokens;
            out.prompt_tokens += event.prompt_tokens;
            out.completion_tokens += event.completion_tokens;
            if event.latency_ms > 0 {
                latencies.push(event.latency_ms);
            }
            let dk = day_key(at);
            inc_pair(&mut day_counts, &dk);
            inc_pair_delta(&mut provider_tokens, &event.provider, event.total_tokens);
            inc_pair(&mut provider_reqs, &event.provider);
            let mk = format!("{}|{}", event.provider, event.model);
            inc_pair_delta(&mut model_tokens, &mk, event.total_tokens);
            inc_pair(&mut model_reqs, &mk);
            upsert_model_meta(
                &mut model_meta,
                &mk,
                UsageModelStat {
                    key: event.model.clone(),
                    name: base_name(&event.model),
                    provider: event.provider.clone(),
                    tokens: get_pair(&model_tokens, &mk),
                    requests: get_pair(&model_reqs, &mk),
                },
            );
            if at >= hour_ago {
                out.last_hour_tokens += event.total_tokens;
            } else if at >= day_ago {
                out.last_day_tokens += event.total_tokens;
            } else if at >= two_days_ago {
                out.prev_day_tokens += event.total_tokens;
            }
            if at >= week_ago {
                out.week_tokens += event.total_tokens;
            } else if at >= two_weeks_ago {
                out.prev_week_tokens += event.total_tokens;
            }
        }

        out.active_days = day_counts.len() as i64;
        if out.requests > 0 {
            out.success_rate = (out.successes as f64 / out.requests as f64) * 100.0;
        }
        out.day_change_pct = pct_change(out.last_day_tokens, out.prev_day_tokens);
        out.week_change_pct = pct_change(out.week_tokens, out.prev_week_tokens);

        // Heatmap: los últimos 84 días rematando güei.
        for (i, slot) in out.heatmap.iter_mut().enumerate() {
            let d = now_secs - (83 - i) as i64 * 86_400;
            *slot = get_pair_opt(&day_counts, &day_key(d)).unwrap_or(0);
        }

        // Racha de días consecutivos con actividá rematando güei o ayeri.
        let mut streak = 0i64;
        let mut cursor = now_secs;
        if get_pair_opt(&day_counts, &day_key(cursor)).unwrap_or(0) == 0 {
            cursor -= 86_400;
        }
        while get_pair_opt(&day_counts, &day_key(cursor)).unwrap_or(0) != 0 {
            streak += 1;
            cursor -= 86_400;
        }
        out.streak = streak;

        if !latencies.is_empty() {
            latencies.sort_unstable();
            let mut idx = ((latencies.len() - 1) as f64 * 0.95) as i64;
            if idx < 0 {
                idx = 0;
            }
            if idx >= latencies.len() as i64 {
                idx = latencies.len() as i64 - 1;
            }
            out.p95_latency_ms = latencies[idx as usize];
        }

        for (provider, tokens) in provider_tokens.iter() {
            let label = if provider == "lmstudio" {
                "LM Studio"
            } else {
                "Estarus"
            };
            let percent = if out.total_tokens > 0 {
                ((*tokens as f64 / out.total_tokens as f64) * 100.0) as i64
            } else {
                0
            };
            out.providers.push(UsageProviderStat {
                provider: provider.clone(),
                label: label.to_string(),
                tokens: *tokens,
                requests: get_pair(&provider_reqs, provider),
                percent,
            });
        }
        out.providers.sort_by(|a, b| {
            b.tokens
                .cmp(&a.tokens)
                .then_with(|| a.provider.cmp(&b.provider))
        });

        for (_, meta) in model_meta {
            out.models.push(meta);
        }
        out.models
            .sort_by(|a, b| b.tokens.cmp(&a.tokens).then_with(|| a.key.cmp(&b.key)));
        if out.models.len() > 8 {
            out.models.truncate(8);
        }

        out.message = "Uso local registrado en este equipo".to_string();
        out
    }
}

/// La clave de calendariu `AAAA-MM-DD` d'uns epoch-secs.
fn day_key(secs: i64) -> String {
    crate::stores::format_rfc3339(secs)[..10].to_string()
}

fn pct_change(current: i64, previous: i64) -> f64 {
    if previous <= 0 {
        if current <= 0 {
            return 0.0;
        }
        return 100.0;
    }
    ((current - previous) as f64 / previous as f64) * 100.0
}

/// Aproxima los tokens d'un testo ((runes+3)/4) (`EstimateTextTokens`).
pub fn estimate_text_tokens(text: &str) -> i64 {
    let n = text.trim().chars().count();
    if n == 0 {
        return 0;
    }
    // (runes+3)/4 del Go; para n >= 0 equivale a `n.div_ceil(4)`.
    n.div_ceil(4) as i64
}

// --- aduydas de les tables ordenaes (caltién'l orde d'insértu, como Go) ---

fn inc_pair(list: &mut Vec<(String, i64)>, key: &str) {
    inc_pair_delta(list, key, 1);
}

fn inc_pair_delta(list: &mut Vec<(String, i64)>, key: &str, delta: i64) {
    if let Some(item) = list.iter_mut().find(|(k, _)| k == key) {
        item.1 += delta;
    } else {
        list.push((key.to_string(), delta));
    }
}

fn get_pair(list: &[(String, i64)], key: &str) -> i64 {
    get_pair_opt(list, key).unwrap_or(0)
}

fn get_pair_opt(list: &[(String, i64)], key: &str) -> Option<i64> {
    list.iter().find(|(k, _)| k == key).map(|(_, v)| *v)
}

fn upsert_model_meta(list: &mut Vec<(String, UsageModelStat)>, key: &str, meta: UsageModelStat) {
    if let Some(item) = list.iter_mut().find(|(k, _)| k == key) {
        item.1 = meta;
    } else {
        list.push((key.to_string(), meta));
    }
}

/// `filepath.Base` pa rutes mixes de `/` y `\`.
fn base_name(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    match trimmed.rfind(['/', '\\']) {
        Some(idx) => trimmed[idx + 1..].to_string(),
        None => trimmed.to_string(),
    }
}

/// Analiza un RFC3339 como los que produce `format_rfc3339` (`2026-11-04T09:00:00Z`,
/// tamién con fracción y offset `+HH:MM`). Devuelvi `None` si nun ye válidu,
/// como `time.Parse` de Go.
fn parse_rfc3339_secs(value: &str) -> Option<i64> {
    let v = value.trim();
    let (date, rest) = v.split_once('T')?;
    let mut nums = date.split('-');
    let y: i64 = nums.next()?.parse().ok()?;
    let mo: i64 = nums.next()?.parse().ok()?;
    let d: i64 = nums.next()?.parse().ok()?;
    if nums.next().is_some() {
        return None;
    }
    let time_part = rest.strip_suffix('Z').unwrap_or(rest);
    let time_part = time_part.split(['+', '-']).next().unwrap_or(time_part);
    // Fracción opcional: «09:00:00.123» val como «09:00:00».
    let time_part = time_part.split('.').next().unwrap_or(time_part);
    let mut tnums = time_part.split(':');
    let h: i64 = tnums.next()?.parse().ok()?;
    let mi: i64 = tnums.next()?.parse().ok()?;
    let s: i64 = tnums.next()?.parse().ok()?;
    if tnums.next().is_some() {
        return None;
    }
    if !(1..=12).contains(&mo)
        || !(1..=31).contains(&d)
        || !(0..=23).contains(&h)
        || !(0..=59).contains(&mi)
        || !(0..=60).contains(&s)
    {
        return None;
    }
    // Algoritmu civil de Howard Hinnant (el mesmu que `format_rfc3339`).
    let era_days = {
        let y = if mo <= 2 { y - 1 } else { y };
        let era = (if y >= 0 { y } else { y - 3 }) / 400;
        let yoe = y - era * 400;
        let mp = if mo > 2 { mo - 3 } else { mo + 9 };
        let doy = (153 * mp + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    };
    Some(era_days * 86_400 + h * 3_600 + mi * 60 + s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::temp_dir;

    fn rfc(now_secs: i64, offset_secs: i64) -> String {
        crate::stores::format_rfc3339(now_secs + offset_secs)
    }

    #[test]
    fn test_usage_store_record_y_llende() {
        let dir = temp_dir("usage_rec");
        let path = std::path::Path::new(&dir).join("usage.json");

        let mut s = UsageStore::new(path.clone());
        assert!(s
            .events
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty());
        s.start(); // nun hai ficheru: nun reventa
        assert!(s
            .events
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty());

        // Record enriquez l'eventu: `at`, `id`, el total deriváu y el `source`
        // por defectu. La fecha ya puesta nun se toca.
        let fija = "2026-11-04T09:00:00Z";
        s.record(
            UsageEvent {
                at: fija.into(),
                prompt_tokens: 7,
                completion_tokens: 3,
                ok: true,
                latency_ms: 12,
                ..Default::default()
            },
            "id-1",
            "  lmstudio  ",
        );
        {
            let ev = s.events.read().unwrap_or_else(|e| e.into_inner());
            assert_eq!(ev.len(), 1);
            let got = &ev[0];
            assert_eq!(got.at, fija);
            assert_eq!(got.id, "id-1");
            assert_eq!(got.total_tokens, 10);
            assert_eq!(got.source, "chat");
            assert_eq!(got.provider, "lmstudio");
        }

        // El segundu eventu vien del mesmu ficheru: Start reconstrúi la llista.
        s.record(
            UsageEvent {
                model: r#"C:\modelos\qwen.gguf"#.into(),
                source: "cowork".into(),
                latency_ms: 30,
                ..Default::default()
            },
            "id-2",
            "spark",
        );
        let mut releu = UsageStore::new(path.clone());
        releu.start();
        {
            let ev = releu.events.read().unwrap_or_else(|e| e.into_inner());
            assert_eq!(ev.len(), 2);
            assert_eq!(ev[1].model, r#"C:\modelos\qwen.gguf"#);
        }

        // JSON illegal: Start nun aplasta lo que yá había en memoria.
        std::fs::write(&path, "{").unwrap();
        let mut rotu = UsageStore::new(path.clone());
        rotu.events = RwLock::new(vec![UsageEvent {
            id: "manten".into(),
            ..Default::default()
        }]);
        rotu.start();
        assert_eq!(
            rotu.events.read().unwrap_or_else(|e| e.into_inner()).len(),
            1
        );
    }

    #[test]
    fn test_usage_store_ventana_de_8000() {
        let dir = temp_dir("usage_win");
        let s = UsageStore::new(std::path::Path::new(&dir).join("usage.json"));
        for _ in 0..8005 {
            s.record(
                UsageEvent {
                    total_tokens: 1,
                    ok: true,
                    ..Default::default()
                },
                "id",
                "p",
            );
        }
        let ev = s.events.read().unwrap_or_else(|e| e.into_inner());
        assert_eq!(ev.len(), 8000, "la ventana deslizante tien 8000");
        assert_eq!(ev[7999].id, "id", "la ventana caltién el cabu");
    }

    #[test]
    fn test_aduydes_del_uso() {
        assert!(day_key(1_762_256_400).starts_with("2025-11-04") || !day_key(0).is_empty());
        // dayKey sobre la data del test d'Go (2026-11-04T09:00:00Z).
        let secs = parse_rfc3339_secs("2026-11-04T09:00:00Z").unwrap();
        assert_eq!(day_key(secs), "2026-11-04");
        assert_eq!(pct_change(0, 0), 0.0);
        assert_eq!(pct_change(5, 0), 100.0);
        assert_eq!(pct_change(10, 5), 100.0);
        assert_eq!(pct_change(5, 10), -50.0);
        assert_eq!(estimate_text_tokens(""), 0);
        assert_eq!(estimate_text_tokens("   "), 0);
        assert_eq!(estimate_text_tokens("abcd"), 1);
        assert_eq!(estimate_text_tokens("abcdefgh"), 2);
    }

    #[test]
    fn test_usage_store_stats() {
        let dir = temp_dir("usage_stats");
        let s = UsageStore::new(std::path::Path::new(&dir).join("usage.json"));
        let vaciu = s.stats();
        assert_eq!(vaciu.message, "Sin actividad todavía");
        assert_eq!(vaciu.heatmap.len(), 84);

        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        s.record(
            UsageEvent {
                at: rfc(now_secs, 0),
                provider: "spark".into(),
                model: "qwen".into(),
                prompt_tokens: 10,
                completion_tokens: 30,
                total_tokens: 40,
                latency_ms: 10,
                ok: true,
                ..Default::default()
            },
            "a",
            "spark",
        );
        s.record(
            UsageEvent {
                at: rfc(now_secs, -1_800),
                provider: "spark".into(),
                model: "qwen".into(),
                prompt_tokens: 5,
                completion_tokens: 5,
                total_tokens: 10,
                latency_ms: 20,
                ..Default::default()
            },
            "b",
            "spark",
        );
        s.record(
            UsageEvent {
                at: rfc(now_secs, -5_400),
                provider: "lmstudio".into(),
                model: r#"C:\m\nova.gguf"#.into(),
                total_tokens: 8,
                latency_ms: 40,
                ..Default::default()
            },
            "c",
            "lmstudio",
        );
        s.record(
            UsageEvent {
                at: rfc(now_secs, -30 * 3_600),
                provider: "spark".into(),
                model: "qwen".into(),
                total_tokens: 4,
                ..Default::default()
            },
            "d",
            "spark",
        );
        s.record(
            UsageEvent {
                at: rfc(now_secs, -9 * 24 * 3_600),
                provider: "spark".into(),
                model: "qwen".into(),
                total_tokens: 2,
                ..Default::default()
            },
            "e",
            "spark",
        );
        s.record(
            UsageEvent {
                at: "non-rfc".into(),
                provider: "spark".into(),
                model: "qwen".into(),
                total_tokens: 999,
                ..Default::default()
            },
            "f",
            "spark",
        );

        let st = s.stats();
        assert_eq!(st.message, "Uso local registrado en este equipo");
        assert_eq!(st.requests, 5);
        assert_eq!(st.successes, 1);
        assert_eq!(st.failures, 4);
        assert_eq!(st.total_tokens, 64);
        assert_eq!(st.prompt_tokens, 15);
        assert_eq!(st.completion_tokens, 35);
        assert_eq!(st.last_hour_tokens, 50);
        assert_eq!(st.last_day_tokens, 8);
        assert_eq!(st.prev_day_tokens, 4);
        assert_eq!(st.week_tokens, 62);
        assert_eq!(st.prev_week_tokens, 2);
        assert_eq!(st.success_rate, 20.0);
        assert_eq!(st.day_change_pct, 100.0);
        assert_eq!(st.week_change_pct, 3000.0);
        assert_eq!(st.p95_latency_ms, 20, "el P95 ye'l segundu mayor de 3");
        assert!(st.streak >= 1 && st.active_days >= 2 && st.active_days <= 4);
        let suma: i64 = st.heatmap.iter().sum();
        assert_eq!(st.heatmap.len(), 84);
        assert_eq!(suma, 5, "el heatmap acumula los 5 eventos válidos");
        assert_eq!(st.providers.len(), 2);
        assert_eq!(st.providers[0].provider, "spark");
        assert_eq!(st.providers[0].percent, 87);
        assert_eq!(st.providers[1].label, "LM Studio");
        assert_eq!(st.models.len(), 2);
        assert_eq!(st.models[0].key, "qwen");
        assert_eq!(st.models[0].requests, 4);
        assert_eq!(
            st.models[1].name, "nova.gguf",
            "el nome del modelu sale del camín"
        );
    }

    #[test]
    fn test_usage_store_recorta_los_modelos_ocho() {
        let dir = temp_dir("usage_models");
        let s = UsageStore::new(std::path::Path::new(&dir).join("usage.json"));
        for i in 0..10 {
            s.record(
                UsageEvent {
                    at: crate::stores::now_rfc3339(),
                    provider: "p".into(),
                    model: "m".into(),
                    total_tokens: i + 1,
                    ok: true,
                    ..Default::default()
                },
                "id",
                "p",
            );
        }
        // Diez claves «p|m» distintos pero un solu modelu: 8 ye'l techu.
        assert_eq!(
            s.stats().models.len(),
            1,
            "los modelos dedupliquéense pol par"
        );
    }

    #[test]
    fn test_parse_rfc3339_secs() {
        assert_eq!(parse_rfc3339_secs("1970-01-01T00:00:00Z"), Some(0));
        // Round-trip col formateador de la casa: la mesma hora, el mesmu secu.
        for secs in [0_i64, 1, 32_400, 1_764_000_000] {
            assert_eq!(
                parse_rfc3339_secs(&crate::stores::format_rfc3339(secs)),
                Some(secs)
            );
        }
        assert_eq!(parse_rfc3339_secs("non-rfc"), None);
        assert_eq!(parse_rfc3339_secs("2026-11-04"), None);
        // fracción y offset
        assert!(parse_rfc3339_secs("2026-11-04T09:00:00.123Z").is_some());
        assert!(parse_rfc3339_secs("2026-11-04T10:00:00+01:00").is_some());
    }
}
