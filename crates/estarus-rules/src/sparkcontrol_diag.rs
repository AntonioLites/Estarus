//! Espejo 1:1 de `internal/estaruscore/rules/sparkcontrol_diag.go`.
//!
//! `SparkControlDiag` espeya los campos de diagnósticu que SparkControl
//! devuelve güei (body.sparkcontrol + cabeceres X-SparkControl-*).

use std::collections::HashMap;

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct SparkControlDiag {
    pub max_tokens_requested: i32,
    pub max_tokens_applied: i32,
    pub max_tokens_clamped: bool,
    pub finish_reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enable_thinking: Option<bool>,
}

/// Cabeceres `http.Header` como mapa de la primera nilai per clave.
type Headers = HashMap<String, String>;

fn header<'a>(headers: &'a Headers, key: &str) -> Option<&'a str> {
    headers.get(key).map(|s| s.as_str())
}

pub fn parse_spark_control_diag(headers: &Headers, body: &[u8]) -> SparkControlDiag {
    let mut d = SparkControlDiag::default();
    if !headers.is_empty() {
        d.max_tokens_requested =
            atoi_header(header(headers, "X-SparkControl-Max-Tokens-Requested").unwrap_or(""));
        d.max_tokens_applied =
            atoi_header(header(headers, "X-SparkControl-Max-Tokens-Applied").unwrap_or(""));
        if let Some(v) = header(headers, "X-SparkControl-Max-Tokens-Clamped") {
            let v = v.trim();
            if !v.is_empty() {
                d.max_tokens_clamped = v == "1" || v.eq_ignore_ascii_case("true");
            }
        }
        if let Some(fr) = header(headers, "X-SparkControl-Finish-Reason") {
            let fr = fr.trim();
            if !fr.is_empty() {
                d.finish_reason = fr.to_string();
            }
        }
        if let Some(v) = header(headers, "X-SparkControl-Enable-Thinking") {
            let v = v.trim();
            if !v.is_empty() {
                d.enable_thinking = Some(v == "1" || v.eq_ignore_ascii_case("true"));
            }
        }
    }
    if body.is_empty() {
        return d;
    }
    #[derive(serde::Deserialize)]
    struct ScBlock {
        #[serde(default)]
        max_tokens_requested: i32,
        #[serde(default)]
        max_tokens_applied: i32,
        #[serde(default)]
        max_tokens_clamped: bool,
        #[serde(default)]
        finish_reason: String,
        #[serde(default)]
        enable_thinking: Option<bool>,
    }
    #[derive(serde::Deserialize)]
    struct Choice {
        #[serde(default)]
        finish_reason: String,
    }
    #[derive(serde::Deserialize)]
    struct Payload {
        #[serde(default)]
        sparkcontrol: Option<ScBlock>,
        #[serde(default)]
        choices: Vec<Choice>,
    }
    let payload: Payload = match serde_json::from_slice(body) {
        Ok(p) => p,
        Err(_) => return d,
    };
    if let Some(sc) = payload.sparkcontrol {
        if sc.max_tokens_requested > 0 {
            d.max_tokens_requested = sc.max_tokens_requested;
        }
        if sc.max_tokens_applied > 0 {
            d.max_tokens_applied = sc.max_tokens_applied;
        }
        d.max_tokens_clamped = sc.max_tokens_clamped;
        if !sc.finish_reason.is_empty() {
            d.finish_reason = sc.finish_reason;
        }
        if sc.enable_thinking.is_some() {
            d.enable_thinking = sc.enable_thinking;
        }
    }
    if d.finish_reason.is_empty() {
        if let Some(first) = payload.choices.first() {
            d.finish_reason = first.finish_reason.clone();
        }
    }
    d
}

pub fn atoi_header(raw: &str) -> i32 {
    let raw = raw.trim();
    if raw.is_empty() {
        return 0;
    }
    raw.parse::<i32>().unwrap_or(0)
}

pub fn set_completion_token_budget(
    payload: &mut serde_json::Map<String, serde_json::Value>,
    max_tokens: i32,
) {
    if max_tokens <= 0 {
        return;
    }
    payload.insert("max_tokens".into(), serde_json::json!(max_tokens));
    // Delles piles compatibles OpenAI prefieren esti nome; el passthrough de
    // Spark aceita dambos.
    payload.insert(
        "max_completion_tokens".into(),
        serde_json::json!(max_tokens),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn headers(pairs: &[(&str, &str)]) -> Headers {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn test_parse_spark_control_diag_headers() {
        let h = headers(&[
            ("X-SparkControl-Max-Tokens-Requested", "512"),
            ("X-SparkControl-Max-Tokens-Applied", "300"),
            ("X-SparkControl-Max-Tokens-Clamped", "true"),
            ("X-SparkControl-Finish-Reason", "stop"),
            ("X-SparkControl-Enable-Thinking", "1"),
        ]);
        let d = parse_spark_control_diag(&h, &[]);
        assert_eq!(d.max_tokens_requested, 512);
        assert_eq!(d.max_tokens_applied, 300);
        assert!(d.max_tokens_clamped);
        assert_eq!(d.finish_reason, "stop");
        assert_eq!(d.enable_thinking, Some(true));

        let h2 = headers(&[("X-SparkControl-Enable-Thinking", "0")]);
        let d2 = parse_spark_control_diag(&h2, &[]);
        assert_eq!(d2.enable_thinking, Some(false));
        let h3 = headers(&[("X-SparkControl-Max-Tokens-Clamped", "no")]);
        assert!(!parse_spark_control_diag(&h3, &[]).max_tokens_clamped);
        let empty = Headers::new();
        let d4 = parse_spark_control_diag(&empty, &[]);
        assert_eq!(d4.max_tokens_requested, 0);
        assert_eq!(d4.finish_reason, "");
        assert_eq!(d4.enable_thinking, None);
    }

    #[test]
    fn test_parse_spark_control_diag_body() {
        let h = headers(&[("X-SparkControl-Max-Tokens-Requested", "512")]);
        let body = br#"{"sparkcontrol":{"max_tokens_requested":900,"max_tokens_applied":0,"max_tokens_clamped":false,"finish_reason":"length","enable_thinking":false}}"#;
        let d = parse_spark_control_diag(&h, body);
        assert_eq!(d.max_tokens_requested, 900);
        assert_eq!(d.max_tokens_applied, 0);
        assert!(!d.max_tokens_clamped);
        assert_eq!(d.finish_reason, "length");
        assert_eq!(d.enable_thinking, Some(false));

        let empty = Headers::new();
        let d2 = parse_spark_control_diag(&empty, br#"{"choices":[{"finish_reason":"stop"}]}"#);
        assert_eq!(d2.finish_reason, "stop");
        let d3 = parse_spark_control_diag(
            &empty,
            br#"{"sparkcontrol":{"finish_reason":""},"choices":[{"finish_reason":"end_turn"}]}"#,
        );
        assert_eq!(d3.finish_reason, "end_turn");
        let h4 = headers(&[("X-SparkControl-Finish-Reason", "stop")]);
        let d4 = parse_spark_control_diag(&h4, br#"{roto"#);
        assert_eq!(d4.finish_reason, "stop");
        let d5 = parse_spark_control_diag(&empty, &[]);
        assert_eq!(d5.finish_reason, "");
    }

    #[test]
    fn test_atoi_header_tres_ramas() {
        assert_eq!(atoi_header("  "), 0);
        assert_eq!(atoi_header(" 42 "), 42);
        assert_eq!(atoi_header("abc"), 0);
    }

    #[test]
    fn test_set_completion_token_budget_ramas() {
        let mut vacio = serde_json::Map::new();
        set_completion_token_budget(&mut vacio, 0);
        assert!(vacio.is_empty());
        set_completion_token_budget(&mut vacio, 512);
        assert_eq!(vacio["max_tokens"], 512);
        assert_eq!(vacio["max_completion_tokens"], 512);
    }
    #[test]
    fn test_parse_spark_control_diag_aplicado() {
        let cabeceras = headers(&[
            ("X-SparkControl-Max-Tokens-Requested", "512"),
            ("X-SparkControl-Finish-Reason", "stop"),
        ]);
        let cuerpo = br#"{"sparkcontrol":{"max_tokens_requested":900,"max_tokens_applied":777,"max_tokens_clamped":true,"finish_reason":"length","enable_thinking":false},"choices":[{"finish_reason":"stop"}]}"#;
        let d = parse_spark_control_diag(&cabeceras, cuerpo);
        assert_eq!(d.max_tokens_requested, 900);
        assert_eq!(d.max_tokens_applied, 777);
        assert!(d.max_tokens_clamped);
        assert_eq!(d.finish_reason, "length");
        assert_eq!(d.enable_thinking, Some(false));
        assert_eq!(d.finish_reason, "length");
        assert_eq!(d.enable_thinking, Some(false));
        let vacio = Headers::new();
        let cero = parse_spark_control_diag(&vacio, &[]);
        assert_eq!(cero.max_tokens_applied, 0);
        assert_eq!(cero.max_tokens_requested, 0);
        assert_eq!(cero.finish_reason, "");
        let roto = parse_spark_control_diag(&vacio, b"{ no es json");
        assert_eq!(roto.max_tokens_applied, 0);
        let solo_opciones =
            parse_spark_control_diag(&vacio, br#"{"choices":[{"finish_reason":"stop"}]}"#);
        assert_eq!(solo_opciones.finish_reason, "stop");
    }
}
