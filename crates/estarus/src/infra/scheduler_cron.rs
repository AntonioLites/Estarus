//! Cron de 5 campos (minuto hora día mes semana), port 1:1 de
//! `Estarus/internal/estarus/infra/scheduler_cron.go`.
//!
//! Semántica ZCode CronCreate: pasos (`*/N`), llistes (`a,b`), rangos (`a-b`).
//! Non se converte a UTC; la hora por defeutu ye la hora llocal del usuariu.
//! El campu de semana acepta 0-7 (0/7 = domingu) y los nomes JAN-DEC / SUN-SAT.

use std::collections::HashMap;

/// Nomes de mes (minúscules).
pub fn cron_month_names() -> HashMap<&'static str, i64> {
    HashMap::from([
        ("jan", 1),
        ("feb", 2),
        ("mar", 3),
        ("apr", 4),
        ("may", 5),
        ("jun", 6),
        ("jul", 7),
        ("aug", 8),
        ("sep", 9),
        ("oct", 10),
        ("nov", 11),
        ("dec", 12),
    ])
}

/// Nomes de selmana (minúscules).
pub fn cron_weekday_names() -> HashMap<&'static str, i64> {
    HashMap::from([
        ("sun", 0),
        ("mon", 1),
        ("tue", 2),
        ("wed", 3),
        ("thu", 4),
        ("fri", 5),
        ("sat", 6),
    ])
}

fn cron_name_value(raw: &str, names: Option<&HashMap<&str, i64>>) -> Option<i64> {
    let names = names?;
    names.get(raw.trim().to_lowercase().as_str()).copied()
}

/// Resuelve un átomu solu (númberu o nome conocíu) a un enteru.
pub fn atom_to_int(raw: &str, names: Option<&HashMap<&str, i64>>) -> Result<i64, String> {
    let raw = raw.trim();
    if let Some(v) = cron_name_value(raw, names) {
        return Ok(v);
    }
    raw.parse::<i64>()
        .map_err(|_| format!("valor no válido {raw:?}"))
}

fn parse_cron_field_internal(
    raw: &str,
    min: i64,
    max: i64,
    names: Option<&HashMap<&str, i64>>,
) -> Result<Vec<i64>, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("campo buit".into());
    }
    let mut seen: Vec<i64> = Vec::new();
    let mut out: Vec<i64> = Vec::new();
    for part in raw.split(',') {
        let part = part.trim();
        if part.is_empty() {
            return Err("lista buida".into());
        }
        let mut step: i64 = 1;
        let base: &str;
        if let Some(i) = part.find('/') {
            base = part[..i].trim();
            let step_raw = part[i + 1..].trim();
            let n = step_raw
                .parse::<i64>()
                .map_err(|_| format!("paso no válido {step_raw:?}"))?;
            if n <= 0 {
                return Err(format!("paso no válido {step_raw:?}"));
            }
            step = n;
        } else {
            base = part;
        }
        let (mut lo, mut hi) = (min, max);
        if base != "*" {
            if let Some(i) = base.find('-') {
                let a = atom_to_int(&base[..i], names)?;
                let b = atom_to_int(&base[i + 1..], names)?;
                lo = a;
                hi = b;
                if a > b {
                    return Err(format!("rango invertido {base:?}"));
                }
            } else {
                let v = atom_to_int(base, names)?;
                lo = v;
                hi = v;
            }
            if lo < min || hi > max {
                return Err(format!("valor fuera de {min}-{max}: {part:?}"));
            }
        }
        let mut v = lo;
        while v <= hi {
            if !seen.contains(&v) {
                seen.push(v);
                out.push(v);
            }
            v += step;
        }
    }
    if out.is_empty() {
        return Err("campo no reconoce".into());
    }
    Ok(out)
}

/// Espon el parsing d'un campu suelu pa les pruebes del root.
pub fn parse_cron_field(raw: &str, min: i64, max: i64) -> Result<Vec<i64>, String> {
    parse_cron_field_internal(raw, min, max, None)
}

/// Versión con mapa de nomes (mes/selmana).
pub fn parse_cron_field_names(
    raw: &str,
    min: i64,
    max: i64,
    names: Option<&HashMap<&str, i64>>,
) -> Result<Vec<i64>, String> {
    parse_cron_field_internal(raw, min, max, names)
}

/// Parsea una espresión cron de 5 campos en llistes de valores ordenaes.
pub fn parse_cron(expr: &str) -> Result<Vec<Vec<i64>>, String> {
    let fields: Vec<&str> = expr.split_whitespace().collect();
    if fields.len() != 5 {
        return Err(format!(
            "són necesários 5 campos (minuto hora dia mes semana), se recibieron {}",
            fields.len()
        ));
    }
    let ranges: [(i64, i64); 5] = [(0, 59), (0, 23), (1, 31), (1, 12), (0, 7)];
    let month = cron_month_names();
    let week = cron_weekday_names();
    let mut parsed: Vec<Vec<i64>> = Vec::with_capacity(5);
    for i in 0..5 {
        let raw = fields[i];
        let (min, max) = ranges[i];
        if raw == "*" {
            parsed.push((min..=max).collect());
            continue;
        }
        let names: Option<&HashMap<&str, i64>> = match i {
            3 => Some(&month),
            4 => Some(&week),
            _ => None,
        };
        match parse_cron_field_internal(raw, min, max, names) {
            Ok(vals) => parsed.push(vals),
            Err(e) => return Err(format!("campo {} ({raw:?}): {e}", i + 1)),
        }
    }
    // Vixie: el día de la semana acepta 0 y 7 como domingu; normalizamos 7→0.
    for v in &mut parsed[4] {
        if *v == 7 {
            *v = 0;
        }
    }
    Ok(parsed)
}

fn in_int_set(v: i64, set: &[i64]) -> bool {
    set.contains(&v)
}

/// Díes/periodu civil dende unos díes d'época (algoritmu de Howard Hinnant).
fn civil_from_days(z_in: i64) -> (i64, i64, i64) {
    let z = z_in + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

/// Aplica la semántica estándar del cron Vixie: si día-del-mes y
/// día-de-la-semana tán los dos restrinxiíos, cúmplise con cualquiera (OR).
pub fn cron_day_matches(secs: i64, dom: &[i64], dow: &[i64]) -> bool {
    let days = secs.div_euclid(86_400);
    let (_, _, d) = civil_from_days(days);
    // Día de la selmana: 1970-01-01 (época) fue xueves = 4 con domingu = 0.
    let weekday = (days + 4).rem_euclid(7);
    let dom_all = dom.len() == 31;
    let dow_all = dow.len() == 8; // 0-7 inclúi domingu en 7 y 0
    let dom_hit = in_int_set(d, dom);
    let dow_hit = in_int_set(weekday, dow);
    if dom_all && dow_all {
        return true;
    }
    if dom_all {
        return dow_hit;
    }
    if dow_all {
        return dom_hit;
    }
    dom_hit || dow_hit
}

/// Devolve la próxima execución estrictamente dempués de `after_secs`
/// (epoch-secs), o `None` si nun hai dientro del horizonte de dos años.
pub fn next_cron_run(expr: &str, after_secs: i64) -> Option<i64> {
    let parsed = parse_cron(expr).ok()?;
    // Empezamos al minutu siguiente pa garantizar estrictamente posterior.
    let mut t = after_secs - after_secs.rem_euclid(60) + 60;
    let horizon = t + 2 * 366 * 86_400; // dos años máx
    while t < horizon {
        let days = t.div_euclid(86_400);
        let rem = t.rem_euclid(86_400);
        let (h, m) = (rem / 3600, (rem % 3600) / 60);
        let (_, month, _) = civil_from_days(days);
        if in_int_set(m, &parsed[0])
            && in_int_set(h, &parsed[1])
            && cron_day_matches(t, &parsed[2], &parsed[4])
            && in_int_set(month, &parsed[3])
        {
            return Some(t);
        }
        t += 60;
    }
    None
}

/// ¿La espresión val?
pub fn valid_cron_expr(expr: &str) -> bool {
    parse_cron(expr).is_ok()
}

fn is_star(field: &str) -> bool {
    field == "*"
}

fn weekday_word(dow: &str) -> String {
    match dow {
        "*" => String::new(),
        "0" | "7" => "domingo".into(),
        "1" => "lunes".into(),
        "2" => "martes".into(),
        "3" => "miércoles".into(),
        "4" => "jueves".into(),
        "5" => "viernes".into(),
        "6" => "sábado".into(),
        "1-5" => "de lunes a viernes".into(),
        _ => {
            if let Some(n) = dow.strip_prefix("*/") {
                format!("cada {n} días")
            } else {
                String::new()
            }
        }
    }
}

fn day_suffix(day_word: &str) -> String {
    if day_word.is_empty() {
        String::new()
    } else {
        format!(", {day_word}")
    }
}

/// Descripción lloisible n'español pa la UI. Cai na espresión cruda si'l
/// patrón nun se reconoce.
pub fn describe_cron(expr: &str) -> String {
    let fields: Vec<&str> = expr.split_whitespace().collect();
    if fields.len() != 5 {
        return expr.to_string();
    }
    let (minute, hour, dom, month, dow) = (fields[0], fields[1], fields[2], fields[3], fields[4]);

    let day_word = weekday_word(dow);
    if day_word.is_empty() && !is_star(dow) {
        return expr.to_string();
    }

    if is_star(minute) && is_star(hour) {
        return if day_word.is_empty() {
            "Cada minuto".into()
        } else {
            format!("Cada minuto, {day_word}")
        };
    }

    if let Some(n) = minute.strip_prefix("*/") {
        return format!("Cada {n} minutos{}", day_suffix(&day_word));
    }
    if hour != "*" {
        if let Ok(h) = hour.parse::<i64>() {
            let mm = if minute != "*" {
                match minute.parse::<i64>() {
                    Ok(mmv) => format!("{mmv:02}"),
                    Err(_) => return expr.to_string(),
                }
            } else {
                "00".into()
            };
            let hm = format!("{h:02}:{mm}");
            if dom != "*" {
                return format!("El día {dom} de cada mes a las {hm}");
            }
            if !day_word.is_empty() {
                return format!("{day_word} a las {hm}");
            }
            if month != "*" {
                return format!("En el mes {month} a las {hm}");
            }
            return format!("Cada día a las {hm}");
        }
    }
    expr.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn join(vals: &[i64]) -> String {
        vals.iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
            .join(",")
    }

    #[test]
    fn test_parse_cron_field_y_name() {
        let pasos = parse_cron_field("*/15", 0, 59).unwrap();
        assert_eq!(join(&pasos), "0,15,30,45");
        let dedup = parse_cron_field("1,1,2", 0, 59).unwrap();
        assert_eq!(join(&dedup), "1,2");

        let nomes = parse_cron_field_names("JAN-Mar", 1, 12, Some(&cron_month_names())).unwrap();
        assert_eq!(join(&nomes), "1,2,3");
        let semana = parse_cron_field_names("MON-FRI", 0, 7, Some(&cron_weekday_names())).unwrap();
        assert_eq!(join(&semana), "1,2,3,4,5");

        // Los cinco fallos estremaos del analizador.
        assert!(
            parse_cron_field("", 0, 59).is_err(),
            "el campu bueu tien que fallar"
        );
        assert!(
            parse_cron_field("1,,2", 0, 59).is_err(),
            "una llista con güecu tien que fallar"
        );
        assert!(
            parse_cron_field("*/0", 0, 59).is_err(),
            "el pasu 0 tien que fallar"
        );
        assert!(
            parse_cron_field("5-3", 0, 59).is_err(),
            "un rango invertíu tien que fallar"
        );
        assert!(
            parse_cron_field("70", 0, 59).is_err(),
            "un valor fuera de rangu tien que fallar"
        );
        assert!(
            parse_cron_field("x", 0, 59).is_err(),
            "un valor non reconocíu tien que fallar"
        );

        // Nomes nel campu que nun los acepta (ensin mapa): 0 y 7 pal dominiu.
        assert_eq!(
            cron_name_value(" JAN ", Some(&cron_month_names())),
            Some(1),
            "cronNameValue recorta y minúsculiza"
        );
        assert_eq!(
            cron_name_value("x", None),
            None,
            "ensin mapa de nomes nun hai acierta"
        );
        assert_eq!(
            cron_name_value("x", Some(&cron_month_names())),
            None,
            "nome desconocíu nun acierta"
        );
        assert_eq!(atom_to_int("SAT", Some(&cron_weekday_names())).unwrap(), 6);
        assert_eq!(atom_to_int(" 12 ", None).unwrap(), 12);
        assert!(
            atom_to_int("x", None).is_err(),
            "atomToInt tien que fallar con «x»"
        );
    }

    #[test]
    fn test_parse_cron_y_la_selmana() {
        let parsed = parse_cron("  0 9 1-5 JAN,DEC 1-5  ").unwrap();
        assert_eq!(parsed.len(), 5);
        assert_eq!(parsed[0], vec![0]);
        assert_eq!(parsed[1], vec![9]);
        assert_eq!(join(&parsed[3]), "1,12", "el mes con nomes");

        // Vixie: el 7 normalízase a 0 (domingu).
        let domingo = parse_cron("0 0 * * 7").unwrap();
        assert_eq!(domingo[4], vec![0], "el 7 hai de normalizase a 0");

        // Estrelles: campu completu pal minutu (60 valores).
        let tou = parse_cron("* * * * *").unwrap();
        assert_eq!(tou[0].len(), 60, "l'estrella expande'l dominiu");

        for malu in ["", "* * * *", "* * * * * *", "60 * * * *", "* * * * x"] {
            assert!(parse_cron(malu).is_err(), "{malu:?} tien que fallar");
        }
        assert!(
            valid_cron_expr("*/20 * * * *"),
            "ValidCronExpr nun reconoció la espresión"
        );
        assert!(
            !valid_cron_expr("solu dos campos"),
            "ValidCronExpr tien que refugar una espresión rota"
        );
    }

    #[test]
    fn test_next_cron_run() {
        // 2026-11-04 09:30 UTC = 1_793_784_600
        let base: i64 = 1_793_784_600;

        // Estrictamente posterior: dende 09:30 la próxima «0 9» ye'l día 5.
        assert_eq!(next_cron_run("0 9 * * *", base), Some(1_793_869_200)); // 2026-11-05 09:00
                                                                           // El mesmu minutu se salta (el cursor arranca nel siguiente).
        assert_eq!(next_cron_run("30 9 * * *", base), Some(1_793_871_000)); // 2026-11-05 09:30
                                                                            // Pasos.
        let nxt = next_cron_run("*/15 * * * *", base).unwrap();
        assert_eq!(
            nxt,
            base - base.rem_euclid(60) + 900,
            "el siguiente pasu de 09:30 ye 09:45"
        );

        // Espresión imposible (30 de febreru): nengún resultu nel horizonte.
        assert_eq!(
            next_cron_run("0 0 30 2 *", base),
            None,
            "el 30 de febreru nun esiste"
        );
        assert_eq!(
            next_cron_run("rota", base),
            None,
            "una espresión rota tien que fallar"
        );
    }

    #[test]
    fn test_cron_day_matches() {
        // 2026-11-04 09:00 UTC (miércoles=3)
        let wed: i64 = 1_793_783_400;
        let all_dom: Vec<i64> = (1..=31).collect();
        let all_dow: Vec<i64> = vec![0, 1, 2, 3, 4, 5, 6, 7];

        assert!(
            cron_day_matches(wed, &all_dom, &all_dow),
            "los dos campos llibres tienen que cumplir"
        );
        assert!(
            cron_day_matches(wed, &all_dom, &[3]),
            "cola selmana restrinxida manda'l so acierta"
        );
        assert!(!cron_day_matches(wed, &all_dom, &[1]));
        assert!(
            cron_day_matches(wed, &[4], &all_dow),
            "col día del mes restrinxíu manda'l so acierta"
        );
        assert!(!cron_day_matches(wed, &[5], &all_dow));
        // Los dos restrinxiíos: semántica Vixie (OR).
        assert!(
            cron_day_matches(wed, &[5], &[3]),
            "cola OR de Vixie basta con un acierta"
        );
        assert!(
            !cron_day_matches(wed, &[5], &[1]),
            "ensin nengún acierta nun hai de cumplir"
        );

        assert!(in_int_set(3, &[1, 2, 3]));
        assert!(!in_int_set(4, &[1, 2, 3]));
        assert!(!in_int_set(1, &[]));
    }

    #[test]
    fn test_describe_cron() {
        let casos: Vec<(&str, &str)> = vec![
            ("* * * * *", "Cada minuto"),
            ("* * * * 1", "Cada minuto, lunes"),
            ("*/20 * * * *", "Cada 20 minutos"),
            ("*/30 * * * 3", "Cada 30 minutos, miércoles"),
            ("0 9 * * *", "Cada día a las 09:00"),
            ("30 8 * * 1-5", "de lunes a viernes a las 08:30"),
            ("0 9 * * 0", "domingo a las 09:00"),
            ("0 9 * * 7", "domingo a las 09:00"),
            ("15 6 * * */2", "cada 2 días a las 06:15"),
            ("0 9 15 * *", "El día 15 de cada mes a las 09:00"),
            ("0 9 * 3 *", "En el mes 3 a las 09:00"),
            ("* * * * * ", "Cada minuto"),
            ("solu tres", "solu tres"),
            ("x 9 * * *", "x 9 * * *"),
            ("99 9 * * *", "Cada día a las 09:99"),
            ("* * * * non-nome", "* * * * non-nome"),
        ];
        for (expr, want) in casos {
            assert_eq!(describe_cron(expr), want, "DescribeCron({expr:?})");
        }

        assert!(is_star("*"));
        assert!(!is_star("1"));
        assert_eq!(day_suffix(""), "");
        assert_eq!(day_suffix("lunes"), ", lunes");

        let dies: Vec<(&str, &str)> = vec![
            ("0", "domingo"),
            ("1", "lunes"),
            ("2", "martes"),
            ("3", "miércoles"),
            ("4", "jueves"),
            ("5", "viernes"),
            ("6", "sábado"),
            ("7", "domingo"),
            ("*", ""),
            ("9", ""),
            ("non", ""),
        ];
        for (dow, want) in dies {
            assert_eq!(weekday_word(dow), want, "weekdayWord({dow:?})");
        }
        assert_eq!(weekday_word("1-5"), "de lunes a viernes");
        assert_eq!(weekday_word("*/2"), "cada 2 días");
    }
}
