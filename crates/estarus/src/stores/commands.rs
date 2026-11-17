//! Comandos «/» (nota 12 §COMMANDS de ZCode), port 1:1 de
//! `commands_store.go` + `commands_builtins.go` + `commands_runtime.go`.
//!
//! Un comando es un archivo .md cuyo nombre de archivo es el comando.
//! Frontmatter flat con `description` (requerido o cuerpo no vacío) y opcional
//! `argument-hint`, `allowed-tools`, `model`; las keys desconocidas se
//! ignoran. El cuerpo se expende con $ARGUMENTS/$1..$n y se manda como prompt
//! al modelo. Precedencia: el primer match gana (usuario > bundled). Se
//! descubre en dos raíces: `%APPDATA%\Estarus\commands` (del usuario) y
//! `commands/` empaquetadas con la app; la raíz del usuario tiene prioridad.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use crate::stores::skills::{list_skills, read_skill, SkillsStore};
use crate::stores::truncate_runes;

/// Paridá de `commandNameRegex` (`^[a-z0-9][a-z0-9_:-]{0,63}$`), sin crate
/// regex: primer carácter [a-z0-9] y el resto (0..63) del conjunto.
fn command_name_valid(name: &str) -> bool {
    let chars: Vec<char> = name.chars().collect();
    if chars.is_empty() || chars.len() > 64 {
        return false;
    }
    if !matches!(chars[0], 'a'..='z' | '0'..='9') {
        return false;
    }
    chars[1..]
        .iter()
        .all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_' | ':' | '-'))
}

/// Paridá de `filepath.Ext`: sufijo desde el último punto (aun si es el
/// primer carácter del nombre, como en `.md`).
fn go_ext(name: &str) -> &str {
    match name.rfind('.') {
        Some(i) => &name[i..],
        None => "",
    }
}

/// `customCommand` describe un comando custom descubierto.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CustomCommand {
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub argument_hint: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub allowed_tools: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model: String,
    pub body: String,
    pub path: String,
    pub source: String,
}

pub const COMMAND_SOURCE_USER: &str = "user";
pub const COMMAND_SOURCE_BUNDLED: &str = "bundled";
pub const COMMAND_SOURCE_PLUGIN: &str = "plugin";

/// `commandsStore` descubre comandos en dos raíces: `%APPDATA%\Estarus\commands`
/// (del usuario) y `commands/` empaquetadas con la app. La raíz del usuario
/// tiene prioridad sobre la empaquetada con el mismo nombre.
pub struct CommandsStore {
    user_dir: PathBuf,
    commands: RwLock<HashMap<String, CustomCommand>>,
}

impl CommandsStore {
    /// Paridá de `newCommandsStore`: `%APPDATA%\Estarus\commands`.
    pub fn new() -> Self {
        Self {
            user_dir: crate::stores::data_dir().join("commands"),
            commands: RwLock::new(HashMap::new()),
        }
    }

    /// Constructor con la raíz de comandos del usuario explícita (paridá del
    /// acceso directo a `s.userDir` en los tests de Go).
    pub fn with_dir(user_dir: PathBuf) -> Self {
        Self {
            user_dir,
            commands: RwLock::new(HashMap::new()),
        }
    }

    /// Raíz de comandos del usuario (los tests de Go la comparan contra Temp).
    pub fn user_dir(&self) -> &Path {
        &self.user_dir
    }

    /// Inyecta un comando directo al mapa (paridá del acceso directo de campo
    /// `s.commands` en los tests de Go).
    pub fn insert(&self, cmd: CustomCommand) {
        self.commands.write().unwrap().insert(cmd.name.clone(), cmd);
    }

    /// Paridá de `start`: bundled, raíces de plugins, y por último la raíz del
    /// usuario (que gana).
    pub fn start(&self, plugin_roots: &[PathBuf]) {
        if let Some(root) = find_bundled_commands_root() {
            self.scan_root(&root, COMMAND_SOURCE_BUNDLED);
        }
        for root in plugin_roots {
            self.scan_root(root, COMMAND_SOURCE_PLUGIN);
        }
        let _ = std::fs::create_dir_all(&self.user_dir);
        self.scan_root(&self.user_dir, COMMAND_SOURCE_USER);
    }

    /// Paridá de `scanPluginRoots`: resincroniza dirs de comandos aportados
    /// por plugins (se usa en runtime; mantener el nombre para que la lista no
    /// cambie).
    pub fn scan_plugin_roots(&self, roots: &[PathBuf]) {
        for root in roots {
            self.scan_root(root, COMMAND_SOURCE_PLUGIN);
        }
    }

    /// Paridá de `scanRoot`: explora root/*.md y registra cada comando válido.
    /// Debe haber descripción o cuerpo no vacío; el nombre se obtiene del
    /// archivo y se valida con el regex del spec.
    pub fn scan_root(&self, root: &Path, source: &str) {
        let entries = match std::fs::read_dir(root) {
            Ok(e) => e,
            Err(_) => return,
        };
        for entry in entries.flatten() {
            let file_name = entry.file_name().to_string_lossy().to_string();
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            if is_dir || !go_ext(&file_name).eq_ignore_ascii_case(".md") {
                continue;
            }
            // El nombre se valida como la nota 12 (regex ^[a-z0-9]...): un
            // nombre con mayúscula/espacio/punto se descarta, no se normaliza.
            let ext = go_ext(&file_name);
            let stem = file_name
                .strip_suffix(ext)
                .unwrap_or(&file_name)
                .to_string();
            if !command_name_valid(&stem) {
                continue;
            }
            let path = root.join(&file_name);
            let raw = match std::fs::read(&path) {
                Ok(r) => r,
                Err(_) => continue,
            };
            let raw = String::from_utf8_lossy(&raw).to_string();
            let Some(cmd) = parse_command_file(&stem, &raw, &path.to_string_lossy(), source) else {
                continue;
            };
            // Precedencia (nota 12 §COMMANDS, primer-match-gana): el usuario
            // gana siempre; entre bundled y plugin, la última raíz escaneada
            // gana.
            let mut commands = self.commands.write().unwrap();
            if let Some(existing) = commands.get(&stem) {
                if existing.source == COMMAND_SOURCE_USER {
                    continue;
                }
            }
            commands.insert(stem, cmd);
        }
    }

    /// Paridá de `list`: catálogo ordenado por nombre.
    pub fn list(&self) -> Vec<CustomCommand> {
        let commands = self.commands.read().unwrap();
        let mut out: Vec<CustomCommand> = commands.values().cloned().collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    /// Paridá de `resolve`.
    pub fn resolve(&self, name: &str) -> Option<CustomCommand> {
        let key = name.trim().to_lowercase();
        self.commands.read().unwrap().get(&key).cloned()
    }
}

impl Default for CommandsStore {
    fn default() -> Self {
        Self::new()
    }
}

/// Paridá de `findBundledCommandsRoot`: localiza la raíz de comandos
/// empaquetadas con la app (desde el ejecutable o el directorio de trabajo),
/// igual que `findBundledSkillsRoot`.
pub fn find_bundled_commands_root() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("commands"));
            candidates.push(dir.join("..").join("commands"));
            candidates.push(dir.join("..").join("..").join("commands"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("commands"));
        candidates.push(cwd.join("..").join("commands"));
        candidates.push(cwd.join("..").join("..").join("commands"));
        candidates.push(cwd.join("..").join("..").join("..").join("commands"));
    }
    candidates.into_iter().find(|path| path.is_dir())
}

/// Paridá de `parseFlatFrontmatter` (frontmatter.go): frontmatter flat estilo
/// nota 12 de ZCode, líneas `key: value`. Soporta multi-línea `>` (doblado con
/// espacio) y `|` (literal, unido con salto). Se define aquí porque
/// `parseCommandFile` y `parseSkillFrontmatter` lo comparten.
pub fn parse_flat_frontmatter(raw: &str) -> HashMap<String, String> {
    let mut values: HashMap<String, String> = HashMap::new();
    let raw = raw.trim();
    if !raw.starts_with("---") {
        return values;
    }
    let lines: Vec<&str> = raw.strip_prefix("---").unwrap_or(raw).split('\n').collect();
    let mut key = String::new();
    let mut folded = String::new();
    let mut fold_lines: Vec<String> = Vec::new();
    // Paridá del `flush` de Go: solo escribe la key con `>` o `|`.
    fn flush(key: &str, folded: &str, fold_lines: &[String], values: &mut HashMap<String, String>) {
        if key.is_empty() {
            return;
        }
        if folded == ">" {
            values.insert(key.to_string(), fold_lines.join(" ").trim().to_string());
        } else if folded == "|" {
            values.insert(key.to_string(), fold_lines.join("\n").trim().to_string());
        }
    }
    for line in lines {
        let trimmed = line.trim();
        if !key.is_empty() && (line.starts_with(' ') || line.starts_with('\t')) {
            if !trimmed.is_empty() {
                fold_lines.push(trimmed.to_string());
            }
            continue;
        }
        flush(&key, &folded, &fold_lines, &mut values);
        key.clear();
        folded.clear();
        fold_lines.clear();
        if trimmed.is_empty() || trimmed == "---" || trimmed == "..." || trimmed.starts_with('#') {
            continue;
        }
        let Some(colon) = trimmed.find(':') else {
            continue;
        };
        if colon == 0 {
            continue;
        }
        let k = trimmed[..colon].trim().to_lowercase();
        let v0 = trimmed[colon + 1..].trim();
        let v = v0.trim_matches(|c| c == '"' || c == '\'').to_string();
        if v == ">" || v == "|" {
            key = k;
            folded = v;
            continue;
        }
        values.insert(k, v);
    }
    flush(&key, &folded, &fold_lines, &mut values);
    values
}

/// Paridá de `parseCommandFile`: interpreta un .md de comando. None = el
/// archivo se descarta (sin descripción ni cuerpo).
pub fn parse_command_file(
    name: &str,
    raw: &str,
    path: &str,
    source: &str,
) -> Option<CustomCommand> {
    let raw = raw.trim();
    if raw.starts_with("---") {
        let body = match raw.find("\n---") {
            Some(idx) => raw[idx + "\n---".len()..]
                .strip_prefix('\n')
                .unwrap_or(&raw[idx + "\n---".len()..])
                .trim()
                .to_string(),
            None => raw.to_string(),
        };
        let vals = parse_flat_frontmatter(raw);
        let desc = vals.get("description").cloned().unwrap_or_default();
        if desc.is_empty() && body.trim().is_empty() {
            return None;
        }
        let mut cmd = CustomCommand {
            name: name.to_string(),
            description: desc,
            argument_hint: vals.get("argument-hint").cloned().unwrap_or_default(),
            allowed_tools: vals.get("allowed-tools").cloned().unwrap_or_default(),
            model: vals.get("model").cloned().unwrap_or_default(),
            body,
            path: path.to_string(),
            source: source.to_string(),
        };
        if cmd.description.chars().count() > 1024 {
            cmd.description = cmd.description.chars().take(1024).collect();
        }
        return Some(cmd);
    }
    if raw.trim().is_empty() {
        return None;
    }
    // Sin frontmatter: la primera línea no-vacía sir de descripción.
    let mut first_line = raw.trim().to_string();
    if let Some(idx) = first_line.find(['\r', '\n']) {
        first_line.truncate(idx);
    }
    Some(CustomCommand {
        name: name.to_string(),
        description: first_line,
        body: raw.to_string(),
        path: path.to_string(),
        source: source.to_string(),
        ..Default::default()
    })
}

// — Built-ins (commands_builtins.go): locales, sin modelo. En ZCode estos
// corren sin llamar el modelo; aquí siguen lo mismo. La persistencia del
// intercambio la hace run_slash_command (finalizeCommandExchange). —

/// Paridá de `builtinCommandNames`.
pub const BUILTIN_COMMAND_NAMES: [&str; 10] = [
    "help",
    "new",
    "mode",
    "model",
    "mcp",
    "skill",
    "automations",
    "perfil",
    "modelio",
    "compact",
];

/// Paridá de `builtinCommandMeta`: (uso, descripción) por nombre.
pub fn builtin_command_meta(name: &str) -> Option<(&'static str, &'static str)> {
    match name {
        "help" => Some((
            "help [comando]",
            "Lista los comandos disponibles, o muestra el detalle de uno.",
        )),
        "new" => Some(("new", "Arranca una conversación nueva.")),
        "mode" => Some((
            "mode [ask|project|autonomous]",
            "Muestra el modo de permisos actual o lo cambia.",
        )),
        "model" => Some((
            "model [list|<nombre>]",
            "Muestra el modelo/proveedor activo o lista los disponibles.",
        )),
        "mcp" => Some((
            "mcp [status|list]",
            "Estado y lista de servidores MCP configurados.",
        )),
        "skill" => Some((
            "skill [<nombre>]",
            "Lista las skills disponibles o muestra una.",
        )),
        "automations" => Some((
            "automations",
            "Resumen de automatizaciones y dónde se gestionan.",
        )),
        "perfil" => Some((
            "perfil",
            "Muestra el perfil de agente activo (model, pensamiento, modo, límites).",
        )),
        "modelio" => Some((
            "modelio [20]",
            "Últimos registros de llamadas al modelo (model_io) para diagnóstico.",
        )),
        "compact" => Some((
            "compact",
            "Resume la conversación y sustituye el historial por el resumen (libera contexto; paridad ZCode).",
        )),
        _ => None,
    }
}

/// Paridá de `slashHelpText`: ayuda del catálogo de comandos.
pub fn slash_help_text(commands: Option<&CommandsStore>, args: &str) -> String {
    let target = args.trim();
    if target.is_empty() {
        let mut b = String::from("Comandos disponibles:\n");
        for name in BUILTIN_COMMAND_NAMES {
            let meta = builtin_command_meta(name).unwrap();
            b.push_str(&format!("- /{name} — {}\n", meta.1));
        }
        if let Some(store) = commands {
            for cmd in store.list() {
                let mut usage = format!("/{}", cmd.name);
                if !cmd.argument_hint.trim().is_empty() {
                    usage.push(' ');
                    usage.push_str(&cmd.argument_hint);
                }
                b.push_str(&format!(
                    "- {usage} — {} ({})\n",
                    cmd.description, cmd.source
                ));
            }
        }
        b.push_str("\nPone /help <comando> para el detalle.");
        return b;
    }
    let target = target.strip_prefix('/').unwrap_or(target).to_lowercase();
    if let Some(meta) = builtin_command_meta(&target) {
        return format!(
            "Comando /{target} — {}\nUso: /{}\n{}",
            meta.1, meta.0, meta.1
        );
    }
    if let Some(cmd) = commands.and_then(|s| s.resolve(&target)) {
        let mut usage = format!("/{}", cmd.name);
        if !cmd.argument_hint.trim().is_empty() {
            usage.push(' ');
            usage.push_str(&cmd.argument_hint);
        }
        return format!(
            "Comando /{} — {}\nUso: {usage}\nFuente: {}",
            cmd.name, cmd.description, cmd.source
        );
    }
    format!("Desconocido comando /{target}. Pone /help para ver los disponibles.")
}

// F8 (bridge App): los handlers de built-ins que dependen de otros
// subsistemas aún sin portear se quedan en Go hasta que exista el App:
//   - `slashMode`        → cowork (`SetCoworkSessionPermission`) + política del
//                          agente (`currentAgentPolicy`,
//                          `normalizeCoworkPermission`).
//   - `slashModel`       → localAI (`GetLocalAIState`, selección de modelos).
//   - `slashMCP`         → hub MCP (`GetMCPStatus`).
//   - `slashAutomations` → almacén de automatizaciones (`GetAutomations`).
//   - `slashPerfil`      → perfiles de agente (`activeAgentProfile`).
//   - `slashModelio`     → anillo model_io (`ListModelIORecords`).
//   - `slashCompactText` → resumen del historial del turno.
// Los helpers puros que usan (`providerDisplayName`, `itoaSimple`, `atoiSafe`,
// `firstNonEmpty`) sí están porteadoos; los que necesitan los tipos del motor
// local (`modelNamespaceList`, `modelKeyContains`, con `LocalModel` /
// `LocalAIState`) llegan con F8.

/// Paridá de `providerDisplayName`.
pub fn provider_display_name(provider: &str) -> String {
    match provider.trim().to_lowercase().as_str() {
        "centralita" => "Centralita / Spark".to_string(),
        "estarus" => "Motor local (GGUF)".to_string(),
        "lmstudio" => "LM Studio".to_string(),
        "" => "sin conectado".to_string(),
        other => other.to_string(),
    }
}

/// Paridá de `itoaSimple` (los negativos caen a «0», como en Go).
pub fn itoa_simple(n: i64) -> String {
    if n <= 0 {
        return "0".to_string();
    }
    let mut digits = Vec::new();
    let mut n = n;
    while n > 0 {
        digits.push(b'0' + (n % 10) as u8);
        n /= 10;
    }
    digits.reverse();
    String::from_utf8(digits).unwrap_or_default()
}

/// Paridá de `atoiSafe`: solo dígitos tras recortar espacios.
pub fn atoi_safe(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let mut n: i64 = 0;
    for r in s.chars() {
        if !r.is_ascii_digit() {
            return None;
        }
        n = n * 10 + (r as u8 - b'0') as i64;
    }
    Some(n)
}

/// Paridá de `firstNonEmpty`: el primer valor no vacío tras recortar espacios.
pub fn first_non_empty(values: &[&str]) -> String {
    for value in values {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    String::new()
}

/// Paridá de `slashSkill`: lista las skills o muestra una.
pub fn slash_skill(skills: Option<&SkillsStore>, args: &str) -> String {
    let name = args.trim().to_lowercase();
    let catalog = list_skills(skills);
    if name.is_empty() {
        if catalog.is_empty() {
            return "No hay skills descubiertas. Dónde: Ajustes → Perfil → Skills disponibles."
                .to_string();
        }
        let mut b = format!(
            "Skills disponibles ({}):",
            itoa_simple(catalog.len() as i64)
        );
        for s in &catalog {
            b.push_str(&format!(
                "\n- {} — {}",
                s.name,
                truncate_runes(&s.description, 120)
            ));
        }
        b.push_str("\nPone /skill <nombre> para ver el contenido de una.");
        return b;
    }
    for s in &catalog {
        if s.name.to_lowercase() == name {
            let body = read_skill(skills, &s.name);
            return format!("Skill {}:\n{}", s.name, truncate_runes(&body, 900));
        }
    }
    format!("No se encontró la skill «{name}». Pone /skill para ver la lista.")
}

// — Runtime (commands_runtime.go): ejecución de comandos «/». —

/// Paridá de `SlashResult`. F8 (bridge App): el campo `Session
/// *CoworkSession` (json "session") llega con el almacén cowork; sin él la
/// sesión no viaja en el resultado, igual que en Go cuando `a.cowork == nil`.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SlashResult {
    /// builtin | prompt | unknown | new
    pub kind: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prompt: String,
    #[serde(rename = "new_chat", default, skip_serializing_if = "is_false")]
    pub new_chat: bool,
}

fn is_false(v: &bool) -> bool {
    !*v
}

pub const SLASH_KIND_BUILTIN: &str = "builtin";
pub const SLASH_KIND_PROMPT: &str = "prompt";
pub const SLASH_KIND_UNKNOWN: &str = "unknown";
pub const SLASH_KIND_NEW: &str = "new";

/// Paridá de `CommandInfo`: describe un comando para la zona informativa
/// (Ayuda) y /help.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CommandInfo {
    pub name: String,
    pub builtin: bool,
    pub usage: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
}

/// Paridá de `RunSlashCommand`: punto único de envío de comandos «/».
/// Devuelve un SlashResult que el frontend interpreta: prompt → envie al
/// modelo; builtin → muestra el texto; new → arranca chat nuevo; unknown →
/// texto de error.
///
/// F8 (bridge App): los built-ins `mode`, `model`, `mcp`, `automations`,
/// `perfil`, `modelio` y `compact` dependen de subsistemas aún sin portear
/// (cowork, localAI, hub MCP, automatizaciones, perfiles, anillo model_io);
/// sus ramas del switch de Go se conectan aquí cuando exista el App. El
/// intercambio de los built-ins (`finalizeCommandExchange`) se persiste en la
/// sesión cowork también en F8.
pub fn run_slash_command(
    commands: Option<&CommandsStore>,
    skills: Option<&SkillsStore>,
    session_id: &str,
    text: &str,
) -> SlashResult {
    let raw = text.trim();
    if raw.is_empty() {
        return finalize_command_exchange(
            session_id,
            raw,
            "Pone /help para ver los comandos disponibles.",
        );
    }
    if !raw.starts_with('/') {
        return SlashResult {
            kind: SLASH_KIND_PROMPT.to_string(),
            prompt: raw.to_string(),
            ..Default::default()
        };
    }
    let (name, args) = parse_slash_line(raw);
    if name.is_empty() {
        return finalize_command_exchange(
            session_id,
            raw,
            "Desconocido comando. Pone /help para ver los disponibles.",
        );
    }

    // Built-ins first; after that, custom commands from the store.
    match name.as_str() {
        "help" => finalize_command_exchange(session_id, raw, &slash_help_text(commands, &args)),
        "new" => SlashResult {
            kind: SLASH_KIND_NEW.to_string(),
            new_chat: true,
            ..Default::default()
        },
        "skill" => finalize_command_exchange(session_id, raw, &slash_skill(skills, &args)),
        // F8 (bridge App): ramas `mode`, `model`, `mcp`, `automations`,
        // `perfil`, `modelio` y `compact` del switch de Go; sin App caen al
        // ramal de comandos custom/desconocido de abajo, como cualquier
        // nombre sin handler.
        _ => {
            if let Some(cmd) = commands.and_then(|s| s.resolve(&name)) {
                let body = expand_command_body(&cmd.body, &args);
                let mut prefix = format!("Comando /{} ({}):\n", cmd.name, cmd.source);
                if !cmd.model.trim().is_empty() {
                    prefix.push_str(&format!("Modelo: {}\n", cmd.model));
                }
                return SlashResult {
                    kind: SLASH_KIND_PROMPT.to_string(),
                    prompt: format!("{prefix}{body}"),
                    ..Default::default()
                };
            }
            finalize_command_exchange_kind(
                SLASH_KIND_UNKNOWN,
                session_id,
                raw,
                &format!("Desconocido comando /{name}. Pone /help para ver los disponibles."),
            )
        }
    }
}

/// Paridá de `finalizeCommandExchange`: agrega la línea del usuario y la
/// respuesta a la sesión (si existe) y devolve el resultado como builtin.
///
/// F8 (bridge App): el apéndice a la sesión (`appendCommandExchange`, con los
/// mensajes user+assistant y `UpdatedAt`) llega con el almacén cowork.
pub fn finalize_command_exchange(
    session_id: &str,
    user_text: &str,
    assistant_text: &str,
) -> SlashResult {
    finalize_command_exchange_kind(SLASH_KIND_BUILTIN, session_id, user_text, assistant_text)
}

/// Paridá de `finalizeCommandExchangeKind`: lo mismo pero con el kind del
/// resultado (builtin o unknown; ambos se persisten en la sesión en F8).
pub fn finalize_command_exchange_kind(
    kind: &str,
    session_id: &str,
    user_text: &str,
    assistant_text: &str,
) -> SlashResult {
    let _ = (session_id, user_text); // F8: se usan con el almacén cowork.
    SlashResult {
        kind: kind.to_string(),
        text: assistant_text.trim().to_string(),
        ..Default::default()
    }
}

/// Paridá de `parseSlashLine`: separa «/nombre» del resto. Devuelve también
/// el nombre normalizado (lowercase, sin «/»).
pub fn parse_slash_line(raw: &str) -> (String, String) {
    let trimmed = raw.trim();
    let no_slash = trimmed.strip_prefix('/').unwrap_or(trimmed);
    let rest = no_slash.trim();
    let (name, args) = match rest.find([' ', '\t', '\r', '\n']) {
        Some(idx) => (rest[..idx].to_string(), rest[idx..].trim().to_string()),
        None => (rest.to_string(), String::new()),
    };
    (name.to_lowercase(), args)
}

/// Busca los tokens `\$ARGUMENTS|\$[0-9]+` (paridá de `commandArgsToken`, sin
/// crate regex) y los sustituye con `f`.
fn replace_args_tokens(body: &str, f: &mut impl FnMut(&str) -> String) -> String {
    let mut out = String::with_capacity(body.len());
    let mut i = 0;
    while i < body.len() {
        if body.as_bytes()[i] == b'$' {
            let rest = &body[i..];
            if let Some(suffix) = rest.strip_prefix("$ARGUMENTS") {
                out.push_str(&f("$ARGUMENTS"));
                i = body.len() - suffix.len();
                continue;
            }
            let digits = rest[1..].bytes().take_while(|b| b.is_ascii_digit()).count();
            if digits > 0 {
                let token = &rest[..1 + digits];
                out.push_str(&f(token));
                i += 1 + digits;
                continue;
            }
        }
        let ch = body[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn has_args_placeholder(body: &str) -> bool {
    let mut found = false;
    replace_args_tokens(body, &mut |t| {
        found = true;
        t.to_string()
    });
    found
}

/// Paridá de `expandCommandBody`: sustituye $ARGUMENTS (texto completo) y
/// $1..$n (posicional, fuera de rango = vacío). Cuando hay argumentos pero no
/// placeholder, se agregan bajo «User arguments:». ${ARGUMENTS} NO se reconoce
/// (soporta solo el formato $ARGUMENTS, nota 12).
pub fn expand_command_body(body: &str, args: &str) -> String {
    let args = args.trim();
    let parts: Vec<&str> = args.split_whitespace().collect();
    let has_placeholder = has_args_placeholder(body);
    let mut replaced = replace_args_tokens(body, &mut |m| {
        if m == "$ARGUMENTS" {
            return args.to_string();
        }
        // Paridá de fmt.Sscanf(m, "$%d", &n): overflow o basura → n = 0 → "".
        let n: i64 = m[1..].parse().unwrap_or(0);
        if n >= 1 && n <= parts.len() as i64 {
            return parts[n as usize - 1].to_string();
        }
        String::new()
    });
    if !args.is_empty() && !has_placeholder {
        replaced = format!("{}\n\nUser arguments:\n{}", replaced.trim(), args);
    }
    replaced.trim().to_string()
}

/// Paridá de `ListCommands`: catálogo completo para la zona informativa (Ayuda)
/// y /help: built-ins + comandos custom de todas las fuentes (con prioridad
/// user > bundled).
pub fn list_commands(commands: Option<&CommandsStore>) -> Vec<CommandInfo> {
    let mut out = Vec::with_capacity(BUILTIN_COMMAND_NAMES.len() + 4);
    for name in BUILTIN_COMMAND_NAMES {
        let meta = builtin_command_meta(name).unwrap();
        out.push(CommandInfo {
            name: name.to_string(),
            builtin: true,
            usage: meta.0.to_string(),
            description: meta.1.to_string(),
            source: String::new(),
        });
    }
    if let Some(store) = commands {
        for cmd in store.list() {
            let mut usage = format!("/{}", cmd.name);
            if !cmd.argument_hint.trim().is_empty() {
                usage.push(' ');
                usage.push_str(&cmd.argument_hint);
            }
            out.push(CommandInfo {
                name: cmd.name,
                builtin: false,
                usage,
                description: cmd.description,
                source: cmd.source,
            });
        }
    }
    out
}

/// Paridá de `permissionLabel`.
pub fn permission_label(permission: &str) -> String {
    match permission.trim().to_lowercase().as_str() {
        "ask" => "Solicitar aprobación (ask)".to_string(),
        "project" => "Aprobar por mí (project)".to_string(),
        "autonomous" => "Acceso completo (autonomous)".to_string(),
        "" => "no configurado".to_string(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stores::skills::{SkillInfo, SKILL_SOURCE_USER};

    fn write_command_file(base: &Path, name: &str, content: &str) {
        std::fs::create_dir_all(base).unwrap();
        std::fs::write(base.join(name), content).unwrap();
    }

    const EXAMPLE_COMMAND_FRONT: &str = "---\ndescription: Un comando de prueba que revisa el código.\nargument-hint: \"<ruta>\"\nallowed-tools: Read, Bash\n---\nRevisa el código en $1 con cuidado:\n$ARGUMENTS\n";

    /// newTestCommandsStore: store con la raíz del usuario en Temp.
    fn new_test_commands_store(tag: &str) -> CommandsStore {
        let dir = crate::tests_support::temp_dir(tag);
        CommandsStore::with_dir(PathBuf::from(&dir).join("user-commandos"))
    }

    // — commands_store_test.go —

    #[test]
    fn test_parse_command_file_valid() {
        let cmd = parse_command_file(
            "revisa",
            EXAMPLE_COMMAND_FRONT,
            "/tmp/revisa.md",
            COMMAND_SOURCE_USER,
        )
        .expect("comando válido no debería ser None");
        assert_eq!(cmd.name, "revisa");
        assert_eq!(
            cmd.description,
            "Un comando de prueba que revisa el código."
        );
        assert_eq!(cmd.argument_hint, "<ruta>");
        assert_eq!(cmd.allowed_tools, "Read, Bash");
        assert!(
            cmd.body.contains("Revisa el código"),
            "body no separado del frontmatter: {:?}",
            cmd.body
        );
    }

    #[test]
    fn test_parse_command_file_requires_description_or_body() {
        assert!(
            parse_command_file(
                "vacio",
                "---\nargument-hint: x\n---\n",
                "/vacio.md",
                COMMAND_SOURCE_USER
            )
            .is_none(),
            "sin descripción ni cuerpo el comando debería dropearse"
        );
        // Sin frontmatter: la primera línea no-vacía sir de descripción.
        let cmd = parse_command_file(
            "notas",
            "Haz un resumen del día.\n\nPuntos importantes:\n- uno\n",
            "/notas.md",
            COMMAND_SOURCE_USER,
        )
        .expect("con cuerpo no-vacío no debería dropearse");
        assert!(
            cmd.body.contains("Puntos importantes"),
            "body incompleto: {:?}",
            cmd.body
        );
    }

    #[test]
    fn test_commands_store_precedence_user_wins() {
        let bundled = PathBuf::from(crate::tests_support::temp_dir("cmds_prec_bundled"));
        write_command_file(
            &bundled,
            "saludo.md",
            "---\ndescription: version empaquetada\n---\nHola desde bundled.\n",
        );
        let user = PathBuf::from(crate::tests_support::temp_dir("cmds_prec_user"));
        write_command_file(
            &user,
            "saludo.md",
            "---\ndescription: version del usuario\n---\nHola desde el usuario.\n",
        );

        let s = new_test_commands_store("cmds_prec");
        s.scan_root(&bundled, COMMAND_SOURCE_BUNDLED);
        s.scan_root(&user, COMMAND_SOURCE_USER);

        let cmd = s.resolve("saludo").expect("comando no descubierto");
        assert!(
            !cmd.body.contains("bundled"),
            "el usuario debería prevalecer: {:?}",
            cmd.body
        );
        assert_eq!(cmd.source, COMMAND_SOURCE_USER);
    }

    #[test]
    fn test_commands_store_drops_invalid_name() {
        let s = new_test_commands_store("cmds_invalidos");
        let root = s.user_dir().to_path_buf();
        write_command_file(
            &root,
            "Dentro.md",
            "---\ndescription: lleva mayúscula\n---\n",
        );
        write_command_file(
            &root,
            "con punto.md",
            "---\ndescription: lleva punto\n---\n",
        );
        write_command_file(&root, "valido.md", "---\ndescription: ok\n---\nhola\n");
        s.scan_root(&root, COMMAND_SOURCE_USER);
        let got = s.list();
        assert!(
            got.len() == 1 && got[0].name == "valido",
            "solo «valido» debería sobrevivir, se obtuvo {:?}",
            got
        );
    }

    #[test]
    fn test_bundled_seed_command_discovered() {
        // Go: t.Skip cuando la raíz empaquetada no está a mano.
        let Some(root) = find_bundled_commands_root() else {
            return; // raíz de comandos empaquetadas no encontrada; skip
        };
        let s = CommandsStore::new();
        s.scan_root(&root, COMMAND_SOURCE_BUNDLED);
        let cmd = s
            .resolve("guia")
            .expect("comando semilla guia no descubierto");
        assert!(
            cmd.description.contains("dónde está cada función"),
            "descripción de la semilla inesperada: {:?}",
            cmd.description
        );
        assert!(
            cmd.body.contains("Planificar un bot"),
            "body de la semilla sin el mapa: {:?}",
            cmd.body
        );
    }

    #[test]
    fn test_expand_command_body_placeholders() {
        let body = "$ARGUMENTS el primer es $1 y el segundo $2, el tercero $3 y el cuarto $4.";
        let got = expand_command_body(body, "uno dos tres");
        assert!(
            got.contains(
                "uno dos tres el primer es uno y el segundo dos, el tercero tres y el cuarto ."
            ),
            "expansión incorrecta: {got:?}"
        );
        // Sin placeholder: los argumentos se agregan bajo User arguments.
        let got2 = expand_command_body("Haz X.", "arg extra");
        assert!(
            got2.contains("User arguments:") && got2.contains("arg extra"),
            "User arguments no agregados: {got2:?}"
        );
        // ${ARGUMENTS} no reconoce; cuerpo sin placeholder no-yet.
        let got3 = expand_command_body("${ARGUMENTS} literal", "");
        assert!(
            got3.contains("${ARGUMENTS} literal"),
            "el literal no debería sustituirse: {got3:?}"
        );
    }

    // — commands_runtime_test.go —

    #[test]
    fn test_run_slash_help_lists_commands() {
        let res = run_slash_command(None, None, "", "/help");
        assert_eq!(res.kind, "builtin", "kind={}", res.kind);
        assert!(
            res.text.contains("Comandos disponibles") && res.text.contains("/help"),
            "help sin la lista: {:?}",
            res.text
        );
    }

    // TestRunSlashModeSetsPermission (Go) necesita el almacén cowork
    // (`appendCommandExchange` + `SetCoworkSessionPermission`): llega con el
    // App en F8.

    #[test]
    fn test_run_slash_custom_command_expands_prompt() {
        let s =
            CommandsStore::with_dir(PathBuf::from(crate::tests_support::temp_dir("cmds_custom")));
        s.insert(CustomCommand {
            name: "revisa".to_string(),
            description: "Revisa el código.".to_string(),
            body: "Revisa el archivo $1 y comprueba la sintaxis.\nComentario: $ARGUMENTS"
                .to_string(),
            ..Default::default()
        });
        let res = run_slash_command(Some(&s), None, "", "/revisa main.go sin errores");
        assert_eq!(res.kind, "prompt", "custom debería ser prompt");
        assert!(
            res.prompt.contains("Revisa el archivo main.go"),
            "prompt sin $1 expando: {:?}",
            res.prompt
        );
        assert!(
            res.prompt.contains("sin errores"),
            "prompt sin $ARGUMENTS expando: {:?}",
            res.prompt
        );
    }

    #[test]
    fn test_run_slash_unknown_command() {
        let res = run_slash_command(None, None, "", "/noexiste algo");
        assert_eq!(res.kind, "unknown", "kind={}", res.kind);
        assert!(
            res.text.to_lowercase().contains("desconocido comando"),
            "texto inesperado: {:?}",
            res.text
        );
    }

    #[test]
    fn test_run_slash_new_command() {
        let res = run_slash_command(None, None, "", "/new");
        assert!(
            res.kind == "new" && res.new_chat,
            "new debería devolver kind=new: {res:?}"
        );
    }

    // TestRunSlashHelpPersistsAssistant (Go): la sesión cowork actualizada
    // (`res.Session` con los mensajes user+assistant) llega con F8.

    #[test]
    fn test_list_commands_includes_builtins_and_custom() {
        let s = CommandsStore::with_dir(PathBuf::from(crate::tests_support::temp_dir("cmds_list")));
        s.insert(CustomCommand {
            name: "minoto".to_string(),
            description: "Un custom.".to_string(),
            body: "hola".to_string(),
            ..Default::default()
        });
        let infos = list_commands(Some(&s));
        let seen: Vec<&str> = infos.iter().map(|i| i.name.as_str()).collect();
        for builtin in BUILTIN_COMMAND_NAMES {
            assert!(
                seen.contains(&builtin),
                "builtin /{builtin} no en ListCommands"
            );
        }
        assert!(seen.contains(&"minoto"), "custom no en ListCommands");
    }

    // — lazu_stores_units_test.go · TestComandosBuiltinsDelChat —
    // Las ramas /mode (cowork), /model con motor (localAI), /mcp (hub),
    // /automations (infra), /perfil (perfiles de agente) y /modelio (anillo
    // model_io) llegan con el App en F8; aquí se espejan las partes que solo
    // necesitan los almacenes porteadoos y las purinas.

    #[test]
    fn test_comandos_builtins_del_chat() {
        let _g = crate::tests_support::env_lock();
        let dir = crate::tests_support::temp_dir("lazu_comandos");
        std::env::set_var("APPDATA", &dir);

        // --- /help ---
        let cmds = CommandsStore::with_dir(PathBuf::from(&dir).join("commands"));
        cmds.insert(CustomCommand {
            name: "nota".to_string(),
            description: "Deixa una nota.".to_string(),
            argument_hint: "<testu>".to_string(),
            source: COMMAND_SOURCE_USER.to_string(),
            body: "x".to_string(),
            ..Default::default()
        });
        let texto = slash_help_text(Some(&cmds), "");
        for want in [
            "/help",
            "/modelio",
            "Deixa una nota. (user)",
            "Pone /help <comando>",
        ] {
            assert!(texto.contains(want), "l'ayuda nun lleva {want:?}:\n{texto}");
        }
        let got = slash_help_text(Some(&cmds), "/mode");
        assert!(
            got.starts_with("Comando /mode") && got.contains("Uso: /mode"),
            "el detalle d'un built-in: {got:?}"
        );
        let got = slash_help_text(Some(&cmds), "nota");
        assert!(
            got.contains("Uso: /nota <testu>") && got.contains("Fuente: user"),
            "el detalle d'un commandu del usuariu: {got:?}"
        );
        let got = slash_help_text(Some(&cmds), "naidien");
        assert!(
            got.contains("Desconocido comando /naidien"),
            "el commandu desconocíu: {got:?}"
        );
        let got = slash_help_text(None, "");
        assert!(
            got.contains("Comandos disponibles"),
            "l'ayuda ensin store: {got:?}"
        );

        // --- /mode --- (cowork + política: F8)
        // --- /model --- (localAI: F8; solo las purinas del nombre de proveedor)
        assert_eq!(
            provider_display_name(" Centralita "),
            "Centralita / Spark",
            "el nome de Centralita"
        );
        assert_eq!(
            provider_display_name("lmstudio"),
            "LM Studio",
            "el nome de LM Studio"
        );
        assert_eq!(
            provider_display_name(""),
            "sin conectado",
            "ensin proveedor"
        );
        assert_eq!(provider_display_name("otru"), "otru", "el nome tal cual");
        // modelKeyContains / modelNamespaceList (LocalModel/LocalAIState): F8.

        // --- /mcp --- (hub MCP: F8)

        // --- /skill ---
        let got = slash_skill(None, "");
        assert!(
            got.contains("No hay skills descubiertas"),
            "les skills ensin store: {got:?}"
        );
        let body = PathBuf::from(&dir).join("SKILL.md");
        std::fs::write(&body, "cuerpu de la skill").unwrap();
        let habil = SkillsStore::with_dir(PathBuf::from(&dir).join("skills"));
        habil.insert(SkillInfo {
            name: "pdf".to_string(),
            description: "d".repeat(200),
            path: body.to_string_lossy().to_string(),
            ..Default::default()
        });
        habil.insert(SkillInfo {
            name: "json".to_string(),
            description: "j".to_string(),
            path: body.to_string_lossy().to_string(),
            ..Default::default()
        });
        let got = slash_skill(Some(&habil), "");
        assert!(
            got.contains("Skills disponibles (2)")
                && got.contains("- pdf — ")
                && !got.contains(&"d".repeat(121)),
            "el llistáu de skills: {got:?}"
        );
        let got = slash_skill(Some(&habil), " PDF ");
        assert!(
            got.contains("Skill pdf:") && got.contains("cuerpu de la skill"),
            "la skill pedida: {got:?}"
        );
        let got = slash_skill(Some(&habil), "naidien");
        assert!(
            got.contains("No se encontró la skill"),
            "la skill inexistente: {got:?}"
        );

        // --- /automations --- (infra.AutomationStore: F8)
        // --- /perfil --- (perfiles de agente: F8)
        // --- /modelio --- (anillo model_io: F8)

        // --- les purinas númeres ---
        assert_eq!(itoa_simple(0), "0", "itoaSimple(0)");
        assert_eq!(itoa_simple(48), "48", "itoaSimple(48)");
        assert_eq!(atoi_safe(" 20 "), Some(20), "atoiSafe");
        assert!(atoi_safe("").is_none(), "atoiSafe col bueu");
        assert!(atoi_safe("1a").is_none(), "atoiSafe con basura");
        assert_eq!(
            first_non_empty(&["", "  ", "val ", ""]),
            "val",
            "firstNonEmpty"
        );
        assert_eq!(first_non_empty(&["", ""]), "", "firstNonEmpty bueu");
    }

    /// La fuente user del catálogo de skills (constante usada por slash_skill).
    #[test]
    fn test_skill_source_user_const() {
        assert_eq!(SKILL_SOURCE_USER, "user");
    }
}
