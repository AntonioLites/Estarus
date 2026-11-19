//! Control del ordenador (computer use), port de
//! `Estarus/internal/estarus/computer_use.go` — parte declarativa: los
//! descriptores OpenAI de las herramientas, la clasificación de escritura, la
//! normalización de puntero, el escalado de capturas y el parseo de teclas
//! (los mapas VK). Las llamadas Win32 (`SendInput`, GDI, UIA) van en el
//! módulo `win32` detrás del seam `ComputerUseExec` que conecta F8: el lazo
//! despacha por nombre con ese seam, igual que el Go llama a sus funciones
//! del paquete.

use serde_json::{json, Value};

use super::turn_context::TurnContext;

/// Las herramientas del control del ordenador (`nativeTool*` de Go; las tres
/// semánticas UIA ya viven en `agent::mod`).
pub const NATIVE_TOOL_SCREEN_SIZE: &str = "screen_size";
pub const NATIVE_TOOL_LIST_WINDOWS: &str = "list_windows";
pub const NATIVE_TOOL_GET_APP_STATE: &str = "get_app_state";
pub const NATIVE_TOOL_SCREENSHOT: &str = "screenshot";
pub const NATIVE_TOOL_CURSOR_POSITION: &str = "cursor_position";
pub const NATIVE_TOOL_CAPTURE_APP: &str = "capture_app";

fn openai_tool(name: &str, description: &str, parameters: Value) -> Value {
    crate::agent::tools_kit::openai_function_tool(name, description, parameters)
}

/// `isComputerWriteTool`: las que escriben en el escritorio (gate de modo
/// plan vía tool_is_mutating; el consentimiento global es el botón maestro).
pub fn is_computer_write_tool(name: &str) -> bool {
    matches!(
        estarus_rules::natives::normalize_native_tool_name(name).as_str(),
        "move_mouse"
            | "click"
            | "drag"
            | "scroll"
            | "type_text"
            | "press_key"
            | crate::agent::NATIVE_TOOL_PRESS_ELEMENT
            | crate::agent::NATIVE_TOOL_SET_ELEMENT_VALUE
            | crate::agent::NATIVE_TOOL_SCROLL_ELEMENT
    )
}

/// `computerToolDefs`: la superficie completa declarada al modelo.
pub fn computer_tool_defs() -> Vec<Value> {
    vec![
        openai_tool(NATIVE_TOOL_SCREENSHOT, "Captura la pantalla completa (todos los monitores) y devuelve la imagen. Úsala para OBSERVAR antes de actuar y para verificar después de un click/tecleo.", json!({"type": "object", "properties": {}})),
        openai_tool(NATIVE_TOOL_SCREEN_SIZE, "Devuelve el tamaño de la pantalla virtual completa en píxeles y el rango de coordenadas válido para move_mouse/click.", json!({"type": "object", "properties": {}})),
        openai_tool(NATIVE_TOOL_CURSOR_POSITION, "Devuelve la posición actual del puntero del ratón en píxeles.", json!({"type": "object", "properties": {}})),
        openai_tool(NATIVE_TOOL_LIST_WINDOWS, "Lista las ventanas abiertas (id, título, pid). Úsala para localizar una app antes de capture_app.", json!({"type": "object", "properties": {}})),
        openai_tool(NATIVE_TOOL_CAPTURE_APP, "Captura una ventana concreta como imagen (por id de list_windows o por título). Devuelve la imagen de esa app sola.", json!({
            "type": "object",
            "properties": {
                "window": {"type": "string", "description": "Id de ventana (de list_windows)"},
                "title": {"type": "string", "description": "Texto del título de la ventana (búsqueda parcial)"},
            },
        })),
        openai_tool("move_mouse", "Mueve el puntero del ratón a una coordenada absoluta (0,0 es la esquina superior izquierda de la pantalla).", json!({
            "type": "object",
            "properties": {
                "x": {"type": "number", "description": "Coordenada X en píxeles"},
                "y": {"type": "number", "description": "Coordenada Y en píxeles"},
            },
            "required": ["x", "y"],
        })),
        openai_tool("click", "Click del ratón. Si pasas x,y mueve antes el puntero ahí. button: left|right|middle (default left). double:true para doble click.", json!({
            "type": "object",
            "properties": {
                "x": {"type": "number", "description": "Coordenada X opcional"},
                "y": {"type": "number", "description": "Coordenada Y opcional"},
                "button": {"type": "string", "enum": ["left", "right", "middle"]},
                "double": {"type": "boolean", "description": "Doble click"},
            },
        })),
        openai_tool("drag", "Arrastra con el ratón manteniendo el botón pulsado desde 'from' [x,y] hasta 'to' [x,y].", json!({
            "type": "object",
            "properties": {
                "from": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2, "description": "[x,y] inicio"},
                "to": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2, "description": "[x,y] destino"},
            },
            "required": ["from", "to"],
        })),
        openai_tool("scroll", "Rueda del ratón en una dirección (amount = clics de rueda, default 3). Opcional x,y para situar el puntero antes.", json!({
            "type": "object",
            "properties": {
                "direction": {"type": "string", "enum": ["up", "down", "left", "right"]},
                "amount": {"type": "number", "description": "Clics de rueda (default 3)"},
                "x": {"type": "number"},
                "y": {"type": "number"},
            },
            "required": ["direction"],
        })),
        openai_tool("type_text", "Teclea texto en el control que tenga el foco de teclado. No hace falta hacer click antes si ya enfocaste algo; el texto se envía carácter a carácter.", json!({
            "type": "object",
            "properties": {
                "text": {"type": "string", "description": "Texto a teclear"},
            },
            "required": ["text"],
        })),
        openai_tool("press_key", "Pulsa una tecla o composición: enter, escape, tab, arrows, f1..f12, o compases con + como ctrl+s, alt+tab, ctrl+shift+esc.", json!({
            "type": "object",
            "properties": {
                "key": {"type": "string", "description": "Tecla o composición (ctrl+s, enter, f5…)"},
            },
            "required": ["key"],
        })),
        openai_tool(NATIVE_TOOL_GET_APP_STATE, "Llee la interfaz de la app per UI Automation: llista los elementus con índiz eN, nome, tribo, valor, bounds y patrones. Passa `window` (id de list_windows) o x,y (punto na pantalla) o denguno (foco). El `state_id` que devuelve sirví pa les demás tools semánticas.", json!({
            "type": "object",
            "properties": {
                "window": {"type": "number", "description": "Id de ventana (HWND, de list_windows)"},
                "x": {"type": "number", "description": "Punto X del hit-test"},
                "y": {"type": "number", "description": "Punto Y del hit-test"},
            },
        })),
        openai_tool(crate::agent::NATIVE_TOOL_PRESS_ELEMENT, "Activa el elemento eN del estado UIA dau (Invoke/Toggle/ExpandCollapse/SelectionItem según el so patrón).", json!({
            "type": "object",
            "properties": {
                "state_id": {"type": "string", "description": "Id devuelto por get_app_state"},
                "index": {"type": "number", "description": "Índiz eN del elemento"},
            },
            "required": ["state_id", "index"],
        })),
        openai_tool(crate::agent::NATIVE_TOOL_SET_ELEMENT_VALUE, "Pon el valor de un elemento de llista/editión per el su patrón Value (ex.: el testo de un campo).", json!({
            "type": "object",
            "properties": {
                "state_id": {"type": "string", "description": "Id devuelto por get_app_state"},
                "index": {"type": "number", "description": "Índiz eN del elemento"},
                "value": {"type": "string", "description": "Valor a poner"},
            },
            "required": ["state_id", "index", "value"],
        })),
        openai_tool(crate::agent::NATIVE_TOOL_SCROLL_ELEMENT, "Hace qu'un elemento entre na vista (ScrollItemIntoView) o scrolle'l so contenío (Scroll). amount: 0..4 = LargeDecrement|SmallDecrement|NoAmount|LargeIncrement|SmallIncrement.", json!({
            "type": "object",
            "properties": {
                "state_id": {"type": "string", "description": "Id devuelto por get_app_state"},
                "index": {"type": "number", "description": "Índiz eN del elemento"},
                "amount": {"type": "number", "description": "0..4 (default 3)"},
            },
            "required": ["state_id", "index"],
        })),
    ]
}

// ---------------------------------------------------------------------------
// Geometría y capturas (parte pura)
// ---------------------------------------------------------------------------

/// `normalizePointerPosition`: mete la coordenada pedida dentro de la pantalla
/// virtual w×h. Devuelve (nx, ny, ok); ok=false si w/h no son válidos.
pub fn normalize_pointer_position(w: i32, h: i32, x: i32, y: i32) -> (i32, i32, bool) {
    if w <= 0 || h <= 0 {
        return (0, 0, false);
    }
    let mut nx = x;
    let mut ny = y;
    if nx < 0 {
        nx = 0;
    }
    if ny < 0 {
        ny = 0;
    }
    if nx >= w {
        nx = w - 1;
    }
    if ny >= h {
        ny = h - 1;
    }
    (nx, ny, true)
}

/// `captureScaleNote`: la nota de escala que viaja con cada captura (el
/// multiplica del MULTI-MONITOR del prompt).
pub fn capture_scale_note(real_w: i32, real_h: i32, out_w: i32, out_h: i32) -> String {
    if real_w <= 0 || real_h <= 0 || out_w <= 0 || out_h <= 0 {
        return String::new();
    }
    if real_w == out_w && real_h == out_h {
        return format!("La captura es 1:1 con la pantalla virtual ({out_w}x{out_h} píxeles).");
    }
    let scale = real_w as f64 / out_w as f64;
    format!(
        "La captura llegó REDUCIDA a {out_w}x{out_h} desde una pantalla virtual de {real_w}x{real_h}. MULTIPLICA las posiciones que midas en la imagen por {:.3} para obtener las coordenadas reales.",
        scale
    )
}

/// `downscaleImageMaxWidth` sin crate de imagen: como las capturas viajan como
/// PNG data-URL y el crate `image` no está en el árbol, el escalado real lo
/// hace el backend Win32 (F8); aquí solo el cálculo del destino.
pub fn downscale_target_size(real_w: i32, real_h: i32, max_w: i32) -> (i32, i32) {
    if real_w <= 0 || real_h <= 0 {
        return (0, 0);
    }
    let max_w = if max_w <= 0 { 2560 } else { max_w };
    if real_w <= max_w {
        return (real_w, real_h);
    }
    let ratio = max_w as f64 / real_w as f64;
    let h = ((real_h as f64 * ratio).round() as i32).max(1);
    (max_w, h)
}

/// El ancho máximo de una captura (`screenshotMaxWidth`).
pub const SCREENSHOT_MAX_WIDTH: i32 = 2560;

// ---------------------------------------------------------------------------
// Teclas (parte pura)
// ---------------------------------------------------------------------------

/// `vkModifierByKeyName`: los modificadores de los compases ctrl+s / alt+tab.
pub fn vk_modifier_by_key_name(name: &str) -> Option<u16> {
    match name.to_lowercase().as_str() {
        "ctrl" | "control" => Some(0x11),
        "alt" => Some(0x12),
        "shift" => Some(0x10),
        "win" | "windows" => Some(0x5B), // VK_LWIN
        _ => None,
    }
}

/// `vkByName`: las teclas nombradas del `press_key`.
pub fn vk_by_name(name: &str) -> Option<u16> {
    match name.to_lowercase().as_str() {
        "enter" | "return" => Some(0x0D),
        "escape" | "esc" => Some(0x1B),
        "tab" => Some(0x09),
        "space" => Some(0x20),
        "backspace" => Some(0x08),
        "delete" | "del" => Some(0x2E),
        "home" => Some(0x24),
        "end" => Some(0x23),
        "pageup" => Some(0x21),
        "pagedown" => Some(0x22),
        "left" | "leftarrow" | "arrowleft" => Some(0x25),
        "up" | "uparrow" | "arrowup" => Some(0x26),
        "right" | "rightarrow" | "arrowright" => Some(0x27),
        "down" | "downarrow" | "arrowdown" => Some(0x28),
        "insert" => Some(0x2D),
        "printscreen" => Some(0x2C),
        _ => {
            // f1..f24
            let lower = name.to_lowercase();
            if let Some(rest) = lower.strip_prefix('f') {
                if let Ok(n) = rest.parse::<u16>() {
                    if (1..=24).contains(&n) {
                        return Some(0x6F + n); // VK_F1 = 0x70
                    }
                }
            }
            // una sola letra o dígito: el VK es el ASCII de la mayúscula
            let mut chars = lower.chars();
            if let (Some(c), None) = (chars.next(), chars.next()) {
                if c.is_ascii_alphanumeric() {
                    return Some(c.to_ascii_uppercase() as u16);
                }
            }
            None
        }
    }
}

/// `keysRequiringExtended`: las teclas que necesitan el flag KEYEVENTF_EXTENDEDKEY.
pub fn key_requires_extended(name: &str) -> bool {
    matches!(
        name.to_lowercase().as_str(),
        "left"
            | "leftarrow"
            | "arrowleft"
            | "right"
            | "rightarrow"
            | "arrowright"
            | "up"
            | "uparrow"
            | "arrowup"
            | "down"
            | "downarrow"
            | "arrowdown"
            | "home"
            | "end"
            | "pageup"
            | "pagedown"
            | "insert"
            | "delete"
            | "del"
    )
}

/// `parseKeyPress`: separa los modificadores del compase (ctrl+shift+esc) y
/// resuelve la tecla principal. Devuelve (mods, main, mainVK).
pub fn parse_key_press(spec: &str) -> Result<(Vec<u16>, String, u16), String> {
    let spec = spec.trim().to_string();
    if spec.is_empty() {
        return Err("tecla vacía".to_string());
    }
    let mut mods: Vec<u16> = Vec::new();
    let mut main = String::new();
    let mut main_vk = 0u16;
    for part in spec.split('+') {
        let part = part.trim();
        if part.is_empty() {
            return Err(format!("composición inválida: {spec}"));
        }
        if let Some(vk) = vk_modifier_by_key_name(part) {
            mods.push(vk);
            continue;
        }
        match vk_by_name(part) {
            Some(vk) => {
                main = part.to_string();
                main_vk = vk;
            }
            None => return Err(format!("tecla desconocida: {part}")),
        }
    }
    if main.is_empty() || main_vk == 0 {
        return Err(format!("sin tecla principal: {spec}"));
    }
    Ok((mods, main, main_vk))
}

/// El seam de ejecución Win32 que conecta F8 (SendInput/GDI/UIA). El lazo
/// despacha por nombre con este trait; cada herramienta devuelve su step.
pub trait ComputerUseExec {
    /// Ejecuta una herramienta de control por nombre con sus args JSON.
    fn exec(
        &mut self,
        ctx: &TurnContext,
        name: &str,
        args_json: &str,
    ) -> estarus_rules::types::AgentToolStep;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_computer_write_tool() {
        // Espejo de isComputerWriteTool: las de acción escriben; las de
        // observación no.
        for tool in [
            "move_mouse",
            "click",
            "drag",
            "scroll",
            "type_text",
            "press_key",
        ] {
            assert!(is_computer_write_tool(tool), "{tool} escribe");
        }
        for tool in [
            "screenshot",
            "screen_size",
            "list_windows",
            "cursor_position",
        ] {
            assert!(!is_computer_write_tool(tool), "{tool} NO escribe");
        }
        // Las UIA semánticas también escriben.
        assert!(is_computer_write_tool("press_element"));
        assert!(is_computer_write_tool("set_element_value"));
    }

    #[test]
    fn test_computer_tool_defs() {
        // Espejo de la superficie: 15 herramientas con nombres únicos.
        let defs = computer_tool_defs();
        assert_eq!(defs.len(), 15);
        let mut names: Vec<String> = defs
            .iter()
            .filter_map(|d| {
                d.get("function")
                    .and_then(|f| f.get("name"))
                    .and_then(|n| n.as_str())
                    .map(String::from)
            })
            .collect();
        let total = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), total, "nombres duplicados");
        // La herramientas base presentes.
        for want in [
            NATIVE_TOOL_SCREENSHOT,
            NATIVE_TOOL_SCREEN_SIZE,
            NATIVE_TOOL_LIST_WINDOWS,
            NATIVE_TOOL_CAPTURE_APP,
            "move_mouse",
            "click",
            "drag",
            "scroll",
            "type_text",
            "press_key",
            NATIVE_TOOL_GET_APP_STATE,
        ] {
            assert!(names.contains(&want.to_string()), "falta {want}");
        }
    }

    #[test]
    fn test_normalize_pointer() {
        // Espejo de normalizePointerPosition: clamp al rango de la pantalla.
        assert_eq!(
            normalize_pointer_position(1920, 1080, 100, 200),
            (100, 200, true)
        );
        assert_eq!(normalize_pointer_position(1920, 1080, -5, -5), (0, 0, true));
        assert_eq!(
            normalize_pointer_position(1920, 1080, 2000, 1200),
            (1919, 1079, true)
        );
        assert_eq!(normalize_pointer_position(0, 0, 1, 1), (0, 0, false));
        assert_eq!(normalize_pointer_position(-1, 100, 0, 0), (0, 0, false));
    }

    #[test]
    fn test_capture_scale_note() {
        // Espejo de captureScaleNote: 1:1 sin nota de escala; reducida con el
        // multiplicador explícito.
        let nota = capture_scale_note(1920, 1080, 1920, 1080);
        assert!(nota.contains("1:1"), "{nota}");
        let nota = capture_scale_note(3840, 2160, 1920, 1080);
        assert!(nota.contains("REDUCIDA"), "{nota}");
        assert!(nota.contains("MULTIPLICA"), "{nota}");
        assert!(nota.contains("3840x2160"), "{nota}");
        assert_eq!(capture_scale_note(0, 0, 0, 0), "");
    }

    #[test]
    fn test_downscale_target_size() {
        // Espejo de downscaleImageMaxWidth (parte del cálculo): hasta 2560 no
        // escala; por encima, proporcional.
        assert_eq!(
            downscale_target_size(1920, 1080, SCREENSHOT_MAX_WIDTH),
            (1920, 1080)
        );
        assert_eq!(
            downscale_target_size(5120, 2880, SCREENSHOT_MAX_WIDTH).0,
            2560
        );
        let (_, h) = downscale_target_size(5120, 2880, SCREENSHOT_MAX_WIDTH);
        assert!(h > 1000 && h < 1500, "proporcional: {h}");
        assert_eq!(downscale_target_size(0, 0, 0), (0, 0));
        assert_eq!(downscale_target_size(100, 50, 0).0, 100, "default 2560");
    }

    #[test]
    fn test_parse_key_press() {
        // Espejo de parseKeyPress: compases con modificadores y teclas sueltas.
        let (mods, main, vk) = parse_key_press("ctrl+s").unwrap();
        assert_eq!(mods, vec![0x11]);
        assert_eq!(main, "s");
        assert_eq!(vk, 0x53);
        let (mods, main, _) = parse_key_press("ctrl+shift+esc").unwrap();
        assert_eq!(mods, vec![0x11, 0x10]);
        assert_eq!(main, "esc");
        let (mods, main, vk) = parse_key_press("enter").unwrap();
        assert!(mods.is_empty());
        assert_eq!(main, "enter");
        assert_eq!(vk, 0x0D);
        let (_, _, vk) = parse_key_press("f5").unwrap();
        assert_eq!(vk, 0x74);
        // Errores legibles.
        assert!(parse_key_press("").is_err());
        assert!(parse_key_press("ctrl+").is_err());
        assert!(parse_key_press("teclainventada").is_err());
        // Teclas extendidas.
        assert!(key_requires_extended("home"));
        assert!(key_requires_extended("arrowleft"));
        assert!(!key_requires_extended("enter"));
    }
}
