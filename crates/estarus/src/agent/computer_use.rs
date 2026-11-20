//! Control del ordenador (computer use), port de
//! `Estarus/internal/estarus/computer_use.go` — parte declarativa: los
//! descriptores OpenAI de las herramientas, la clasificación de escritura, la
//! normalización de puntero, el escalado de capturas y el parseo de teclas
//! (los mapas VK). Las llamadas Win32 (`SendInput`, GDI, UIA) van en el
//! módulo `win32` detrás del seam `ComputerUseExec` que conecta F8: el lazo
//! despacha por nombre con ese seam, igual que el Go llama a sus funciones
//! del paquete.

use estarus_rules::types::AgentToolStep;
use serde_json::{json, Value};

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
        "alt" | "option" => Some(0x12),
        "shift" => Some(0x10),
        "win" | "windows" | "super" | "cmd" | "meta" => Some(0x5B), // VK_LWIN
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
        "comma" => Some(0xBC),
        "period" => Some(0xBE),
        "slash" => Some(0xBF),
        "semicolon" => Some(0xBA),
        "quote" => Some(0xDE),
        "backslash" => Some(0xDC),
        "minus" => Some(0xBD),
        "equals" => Some(0xBB),
        "backquote" => Some(0xC0),
        "numlock" => Some(0x90),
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
        "up" | "down"
            | "left"
            | "right"
            | "home"
            | "end"
            | "pageup"
            | "pagedown"
            | "pgup"
            | "pgdn"
            | "insert"
            | "delete"
            | "del"
            | "enter"
            | "numlock"
            | "printscreen"
    )
}

/// `parseKeyPress`: separa los modificadores del compase (ctrl+shift+esc) y
/// resuelve la tecla principal. Devuelve (mods, main, mainVK).
pub fn parse_key_press(spec: &str) -> Result<(Vec<u16>, String, u16), String> {
    let spec = spec.trim().to_lowercase();
    if spec.is_empty() {
        return Err("tecla vacía".to_string());
    }
    let names: Vec<&str> = spec
        .split('+')
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect();
    if names.is_empty() {
        return Err("tecla vacía".to_string());
    }
    let mut mods: Vec<u16> = Vec::new();
    for n in &names[..names.len() - 1] {
        match vk_modifier_by_key_name(n) {
            Some(vk) => mods.push(vk),
            None => {
                return Err(format!(
                    "modificador desconocido: {n} (usa ctrl, alt, shift o win)"
                ))
            }
        }
    }
    let main = names[names.len() - 1].to_string();
    let Some(vk) = vk_by_name(&main) else {
        return Err(format!("tecla desconocida: {main}"));
    };
    Ok((mods, main, vk))
}

// ---------------------------------------------------------------------------
// execComputerUseTool (computer_use.go + computer_use_capture_guard.go)
// ---------------------------------------------------------------------------

/// El timeout de captura (`computerCaptureTimeout`, 8 s): una captura colgada
/// no puede colgar un turno entero.
pub const COMPUTER_CAPTURE_TIMEOUT_SECS: u64 = 8;

const MOUSEEVENTF_LEFTDOWN: u32 = 0x0002;
const MOUSEEVENTF_LEFTUP: u32 = 0x0004;

/// `computerStepWithDeadline`: ejecuta una captura con tope duro (8 s).
fn computer_step_with_deadline(
    name: &str,
    f: impl FnOnce() -> AgentToolStep + Send + 'static,
) -> AgentToolStep {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    match rx.recv_timeout(std::time::Duration::from_secs(COMPUTER_CAPTURE_TIMEOUT_SECS)) {
        Ok(step) => step,
        Err(_) => crate::agent::native_tools::tool_fail(
            name,
            &format!(
                "La captura agotó su tiempo límite ({}s): el escritorio no respondió. Reintenta una vez; si vuelve a fallar, continúa la tarea sin captura.",
                COMPUTER_CAPTURE_TIMEOUT_SECS
            ),
        ),
    }
}

/// `computerScreenshotStep`.
fn computer_screenshot_step() -> AgentToolStep {
    let name = NATIVE_TOOL_SCREENSHOT;
    let img = match crate::agent::win32::capture_virtual_screen() {
        Ok(img) => img,
        Err(e) => return crate::agent::native_tools::tool_fail(name, &e),
    };
    let (w, h) = (img.w, img.h);
    let img = crate::agent::win32::downscale_image_max_width(&img, SCREENSHOT_MAX_WIDTH);
    let (dw, dh) = (img.w, img.h);
    let url = match crate::agent::win32::png_data_url(&img) {
        Ok(url) => url,
        Err(e) => return crate::agent::native_tools::tool_fail(name, &e),
    };
    AgentToolStep {
        name: name.to_string(),
        title: "Captura de pantalla".to_string(),
        content: format!(
            "Captura de TODO el escritorio ({} pantallas) lista. {}",
            crate::agent::win32::monitor_rects().len(),
            capture_scale_note(w, h, dw, dh)
        ),
        preview: Some(format!("{dw}×{dh}")),
        images: vec![url],
        ..Default::default()
    }
}

/// `computerCaptureAppStep`.
fn computer_capture_app_step(args: &serde_json::Map<String, serde_json::Value>) -> AgentToolStep {
    let name = NATIVE_TOOL_CAPTURE_APP;
    let window_arg = estarus_rules::natives::string_arg(args, &["window", "id"]);
    let title_arg = estarus_rules::natives::string_arg(args, &["title"]);
    let win = match crate::agent::win32::resolve_window_handle(&window_arg, &title_arg) {
        Ok(w) => w,
        Err(e) => return crate::agent::native_tools::tool_fail(name, &e),
    };
    let (img, rect) = match crate::agent::win32::capture_window(win.id as _) {
        Ok(result) => result,
        Err(e) => return crate::agent::native_tools::tool_fail(name, &e),
    };
    let (ox, oy, _, _) = crate::agent::win32::virtual_screen_origin_size();
    let (real_w, real_h) = (img.w, img.h);
    let img = crate::agent::win32::downscale_image_max_width(&img, SCREENSHOT_MAX_WIDTH);
    let (dw, dh) = (img.w, img.h);
    let url = match crate::agent::win32::png_data_url(&img) {
        Ok(url) => url,
        Err(e) => return crate::agent::native_tools::tool_fail(name, &e),
    };
    AgentToolStep {
        name: name.to_string(),
        title: format!("Captura de «{}»", win.title),
        content: format!(
            "Captura de la ventana «{}» lista. {} Origen de la ventana en el escritorio virtual: ({}, {}) — para click dentro de la ventana, multiplica la posición de la imagen por la escala y suma ese origen.",
            win.title,
            capture_scale_note(real_w, real_h, dw, dh),
            rect.left - ox,
            rect.top - oy
        ),
        preview: Some(format!("{dw}×{dh}")),
        images: vec![url],
        ..Default::default()
    }
}

/// `coordArg`: lee un array [x,y] del argumento dado.
fn coord_arg(args: &serde_json::Map<String, serde_json::Value>, key: &str) -> Option<[i64; 2]> {
    let raw = args.get(key)?;
    let arr = raw.as_array()?;
    if arr.len() < 2 {
        return None;
    }
    let x = arr[0].as_i64()?;
    let y = arr[1].as_i64()?;
    if x >= 0 && y >= 0 {
        Some([x, y])
    } else {
        None
    }
}

/// `execComputerUseTool`: el despacho de las herramientas de control.
pub fn exec_computer_use_tool(
    name: &str,
    args: &serde_json::Map<String, serde_json::Value>,
) -> AgentToolStep {
    let name_norm = name.trim().to_string();
    match name_norm.as_str() {
        NATIVE_TOOL_SCREEN_SIZE => {
            let (ox, oy, w, h) = crate::agent::win32::virtual_screen_origin_size();
            let mut b = format!(
                "Escritorio virtual completo: {w}×{h} px. Coordenadas válidas: x en 0..{}, y en 0..{}, con (0,0) en la esquina superior izquierda del escritorio virtual.",
                w - 1, h - 1
            );
            let mons = crate::agent::win32::monitor_rects();
            if mons.len() > 1 {
                b.push_str(" Monitores:");
                for (i, m) in mons.iter().enumerate() {
                    let tag = if m.primary { " (principal)" } else { "" };
                    b.push_str(&format!(
                        " #{}: x {}..{}, y {}..{}{},",
                        i + 1,
                        m.left - ox,
                        m.right - ox - 1,
                        m.top - oy,
                        m.bottom - oy - 1,
                        tag
                    ));
                }
                let s = b.trim_end_matches(',').to_string();
                b = s;
                b.push_str(". Cada rango está dentro del escritorio virtual: usa esas x/y directamente, no hace falta ajustar nada.");
            }
            AgentToolStep {
                name: name_norm,
                title: "Tamaño de pantalla".to_string(),
                content: b,
                ..Default::default()
            }
        }
        NATIVE_TOOL_CURSOR_POSITION => {
            let (x, y) = match crate::agent::win32::cursor_position() {
                Ok(pos) => pos,
                Err(e) => return crate::agent::native_tools::tool_fail(&name_norm, &e),
            };
            AgentToolStep {
                name: name_norm,
                title: "Posición del puntero".to_string(),
                content: format!("Puntero en ({x}, {y})."),
                ..Default::default()
            }
        }
        NATIVE_TOOL_SCREENSHOT => computer_step_with_deadline(&name_norm, computer_screenshot_step),
        NATIVE_TOOL_CAPTURE_APP => {
            let args = args.clone();
            computer_step_with_deadline(&name_norm, move || computer_capture_app_step(&args))
        }
        NATIVE_TOOL_LIST_WINDOWS => {
            let windows = crate::agent::win32::list_top_windows();
            if windows.is_empty() {
                return AgentToolStep {
                    name: name_norm,
                    title: "Ventanas abiertas".to_string(),
                    content: "No se encontraron ventanas visibles.".to_string(),
                    ..Default::default()
                };
            }
            let mut b = format!("{} ventanas:\n", windows.len());
            for (i, w) in windows.iter().enumerate() {
                if i >= 60 {
                    b.push_str(&format!("… y {} más\n", windows.len() - 60));
                    break;
                }
                let marker = if w.foreground { " (enfocada)" } else { "" };
                b.push_str(&format!(
                    "- [{}] «{}»{} (pid {}) en ({}, {}) tamaño {}x{}\n",
                    w.id,
                    crate::stores::truncate_runes(&w.title, 70),
                    marker,
                    w.pid,
                    w.x,
                    w.y,
                    w.w,
                    w.h
                ));
            }
            AgentToolStep {
                name: name_norm,
                title: "Ventanas abiertas".to_string(),
                content: b.trim().to_string(),
                ..Default::default()
            }
        }
        "move_mouse" => {
            let x = crate::agent::native_tools::int_arg(args, 0, &["x", "X"]);
            let y = crate::agent::native_tools::int_arg(args, 0, &["y", "Y"]);
            let (ox, oy, w, h) = crate::agent::win32::virtual_screen_origin_size();
            if x < 0 || y < 0 || x >= w || y >= h {
                return crate::agent::native_tools::tool_fail(&name_norm, &format!(
                    "coordenada ({x},{y}) fuera del escritorio virtual {w}×{h}; llama screen_size para ver el rango de cada monitor"
                ));
            }
            if let Err(e) = crate::agent::win32::move_pointer_to(x, y) {
                return crate::agent::native_tools::tool_fail(&name_norm, &e);
            }
            let mut where_str = format!("({x}, {y})");
            let label = crate::agent::win32::monitor_label_at(
                ox,
                oy,
                &crate::agent::win32::monitor_rects(),
                x,
                y,
            );
            if !label.is_empty() {
                where_str += &format!(" — {label}");
            }
            AgentToolStep {
                name: name_norm,
                title: "Mover puntero".to_string(),
                content: format!("Puntero movido a {where_str}."),
                ..Default::default()
            }
        }
        "click" => {
            let mut button = estarus_rules::natives::string_arg(args, &["button", "boton"]);
            if button.is_empty() {
                button = "left".to_string();
            }
            let double = crate::agent::native_tools::bool_arg(args, &["double", "double_click"]);
            let x = crate::agent::native_tools::int_arg(args, -1, &["x", "X"]);
            let y = crate::agent::native_tools::int_arg(args, -1, &["y", "Y"]);
            if x >= 0 && y >= 0 {
                if let Err(e) = crate::agent::win32::move_pointer_to(x, y) {
                    return crate::agent::native_tools::tool_fail(&name_norm, &e);
                }
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
            if let Err(e) = crate::agent::win32::click_button(&button, double) {
                return crate::agent::native_tools::tool_fail(&name_norm, &e);
            }
            let where_str = if x >= 0 && y >= 0 {
                format!("en ({x}, {y})")
            } else {
                "en la posición actual del puntero".to_string()
            };
            let kind = match button.to_lowercase().as_str() {
                "left" => "izquierdo",
                "right" => "derecho",
                "middle" => "central",
                _ => &button,
            };
            let kind = if double {
                format!("doble {kind}")
            } else {
                kind.to_string()
            };
            AgentToolStep {
                name: name_norm,
                title: "Click".to_string(),
                content: format!("Click {kind} {where_str}."),
                ..Default::default()
            }
        }
        "drag" => {
            let from = coord_arg(args, "from");
            let to = coord_arg(args, "to");
            let (Some(from), Some(to)) = (from, to) else {
                return crate::agent::native_tools::tool_fail(
                    &name_norm,
                    "Faltan from [x,y] y to [x,y].",
                );
            };
            if let Err(e) = crate::agent::win32::move_pointer_to(from[0] as i32, from[1] as i32) {
                return crate::agent::native_tools::tool_fail(&name_norm, &e);
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
            if let Err(e) = crate::agent::win32::send_mouse_input(0, 0, 0, MOUSEEVENTF_LEFTDOWN) {
                return crate::agent::native_tools::tool_fail(&name_norm, &e);
            }
            if let Err(e) = crate::agent::win32::move_pointer_to(to[0] as i32, to[1] as i32) {
                let _ = crate::agent::win32::send_mouse_input(0, 0, 0, MOUSEEVENTF_LEFTUP);
                return crate::agent::native_tools::tool_fail(&name_norm, &e);
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
            if let Err(e) = crate::agent::win32::send_mouse_input(0, 0, 0, MOUSEEVENTF_LEFTUP) {
                return crate::agent::native_tools::tool_fail(&name_norm, &e);
            }
            AgentToolStep {
                name: name_norm,
                title: "Arrastrar".to_string(),
                content: format!(
                    "Arrastrado de ({}, {}) a ({}, {}).",
                    from[0], from[1], to[0], to[1]
                ),
                ..Default::default()
            }
        }
        "scroll" => {
            let direction = estarus_rules::natives::string_arg(args, &["direction", "dir"]);
            let amount = crate::agent::native_tools::int_arg(args, 3, &["amount"]);
            let x = crate::agent::native_tools::int_arg(args, -1, &["x", "X"]);
            let y = crate::agent::native_tools::int_arg(args, -1, &["y", "Y"]);
            if x >= 0 && y >= 0 {
                if let Err(e) = crate::agent::win32::move_pointer_to(x, y) {
                    return crate::agent::native_tools::tool_fail(&name_norm, &e);
                }
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
            if let Err(e) = crate::agent::win32::scroll_wheel(&direction, amount) {
                return crate::agent::native_tools::tool_fail(&name_norm, &e);
            }
            AgentToolStep {
                name: name_norm,
                title: "Scroll".to_string(),
                content: format!("Scroll {direction} ({amount})."),
                ..Default::default()
            }
        }
        "type_text" => {
            let text = estarus_rules::natives::string_arg(args, &["text", "texto", "content"]);
            if text.is_empty() {
                return crate::agent::native_tools::tool_fail(&name_norm, "Falta el texto.");
            }
            if let Err(e) = crate::agent::win32::type_unicode_text(&text) {
                return crate::agent::native_tools::tool_fail(&name_norm, &e);
            }
            AgentToolStep {
                name: name_norm,
                title: "Teclear texto".to_string(),
                content: format!(
                    "Tecleado en el control enfocado: «{}»",
                    crate::stores::truncate_runes(&text, 80)
                ),
                ..Default::default()
            }
        }
        "press_key" => {
            let key = estarus_rules::natives::string_arg(args, &["key", "tecla", "combo"]);
            let parsed = match parse_key_press(&key) {
                Ok(p) => p,
                Err(e) => return crate::agent::native_tools::tool_fail(&name_norm, &e),
            };
            if let Err(e) = crate::agent::win32::press_key_spec(&key, &parsed) {
                return crate::agent::native_tools::tool_fail(&name_norm, &e);
            }
            AgentToolStep {
                name: name_norm,
                title: "Pulsar tecla".to_string(),
                content: format!("Pulsada la tecla/composición: {key}"),
                ..Default::default()
            }
        }
        NATIVE_TOOL_GET_APP_STATE => {
            let args = args.clone();
            computer_step_with_deadline(&name_norm, move || crate::agent::uia::get_app_state(&args))
        }
        crate::agent::NATIVE_TOOL_PRESS_ELEMENT => {
            let args = args.clone();
            crate::agent::uia::press_element(&args)
        }
        crate::agent::NATIVE_TOOL_SET_ELEMENT_VALUE => {
            let args = args.clone();
            crate::agent::uia::set_element_value(&args)
        }
        crate::agent::NATIVE_TOOL_SCROLL_ELEMENT => {
            let args = args.clone();
            crate::agent::uia::scroll_element(&args)
        }
        _ => crate::agent::native_tools::tool_fail(
            &name_norm,
            &format!("Herramienta de control desconocida: {name_norm}"),
        ),
    }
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
        assert!(key_requires_extended("left"));
        assert!(key_requires_extended("enter"), "el Go lo incluye");
    }
}
