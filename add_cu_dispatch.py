import pathlib

p = pathlib.Path("crates/estarus/src/agent/computer_use.rs")
t = p.read_text(encoding="utf-8")

# 1) corregir capture_scale_note a paridad exacta del Go
old_scale = """/// `captureScaleNote`: la nota de escala que viaja con cada captura (el
/// multiplica del MULTI-MONITOR del prompt).
pub fn capture_scale_note(real_w: i32, real_h: i32, out_w: i32, out_h: i32) -> String {
    if real_w <= 0 || real_h <= 0 || out_w <= 0 || out_h <= 0 {
        return String::new();
    }
    if real_w == out_w && real_h == out_h {
        return format!(
            "La captura es 1:1 con la pantalla virtual ({out_w}x{out_h} píxeles)."
        );
    }
    let scale = real_w as f64 / out_w as f64;
    format!(
        "La captura llegó REDUCIDA a {out_w}x{out_h} desde una pantalla virtual de {real_w}x{real_h}. MULTIPLICA las posiciones que midas en la imagen por {:.3} para obtener las coordenadas reales.",
        scale
    )
}"""
new_scale = """/// `captureScaleNote` (paridad exacta del Go).
pub fn capture_scale_note(real_w: i32, real_h: i32, out_w: i32, out_h: i32) -> String {
    if out_w >= real_w || real_w <= 0 {
        return format!("Imagen 1:1 ({real_w}×{real_h}): las posiciones de la imagen valen como coordenadas de pantalla.");
    }
    let factor = real_w as f64 / out_w as f64;
    format!("Imagen reducida: pantalla {real_w}×{real_h} → imagen {out_w}×{out_h} (escala {factor:.2}×). Multiplica las posiciones que midas en la imagen por {factor:.2} para obtener coordenadas de pantalla.")
}"""
assert old_scale in t, "scale"
t = t.replace(old_scale, new_scale)

# 2) añadir exec_computer_use_tool y helpers antes de los tests
anchor = "#[cfg(test)]\nmod tests {"
dispatch = r'''// ---------------------------------------------------------------------------
// execComputerUseTool (computer_use.go + computer_use_capture_guard.go)
// ---------------------------------------------------------------------------

/// El timeout de captura (`computerCaptureTimeout`, 8 s): una captura colgada
/// no puede colgar un turno entero.
pub const COMPUTER_CAPTURE_TIMEOUT_SECS: u64 = 8;

/// `computerStepWithDeadline`: ejecuta una captura con tope duro (8 s). La
/// thread de fondo puede quedar bloqueada si el driver cuelga la llamada: se
/// acepta a cambio de no congelar el turno.
fn computer_step_with_deadline(name: &str, f: impl FnOnce() -> AgentToolStep + Send + 'static) -> AgentToolStep {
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
    let hwnd = win.id as isize;
    let (img, rect) = match crate::agent::win32::capture_window(hwnd as _) {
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
                        i + 1, m.left - ox, m.right - ox - 1, m.top - oy, m.bottom - oy - 1, tag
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
            let x = estarus_rules::natives::int_arg(args, 0, &["x", "X"]);
            let y = estarus_rules::natives::int_arg(args, 0, &["y", "Y"]);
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
            let label = crate::agent::win32::monitor_label_at(ox, oy, &crate::agent::win32::monitor_rects(), x, y);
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
            let double = estarus_rules::natives::bool_arg(args, &["double", "double_click"]);
            let x = estarus_rules::natives::int_arg(args, -1, &["x", "X"]);
            let y = estarus_rules::natives::int_arg(args, -1, &["y", "Y"]);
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
            let mut kind = match button.to_lowercase().as_str() {
                "left" => "izquierdo",
                "right" => "derecho",
                "middle" => "central",
                _ => &button,
            }.to_string();
            if double {
                kind = format!("doble {kind}");
            }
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
                return crate::agent::native_tools::tool_fail(&name_norm, "Faltan from [x,y] y to [x,y].");
            };
            if let Err(e) = crate::agent::win32::move_pointer_to(from[0], from[1]) {
                return crate::agent::native_tools::tool_fail(&name_norm, &e);
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
            if let Err(e) = crate::agent::win32::send_mouse_input(0, 0, 0, MOUSEEVENTF_LEFTDOWN) {
                return crate::agent::native_tools::tool_fail(&name_norm, &e);
            }
            if let Err(e) = crate::agent::win32::move_pointer_to(to[0], to[1]) {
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
                content: format!("Arrastrado de ({}, {}) a ({}, {}).", from[0], from[1], to[0], to[1]),
                ..Default::default()
            }
        }
        "scroll" => {
            let direction = estarus_rules::natives::string_arg(args, &["direction", "dir"]);
            let amount = estarus_rules::natives::int_arg(args, 3, &["amount"]);
            let x = estarus_rules::natives::int_arg(args, -1, &["x", "X"]);
            let y = estarus_rules::natives::int_arg(args, -1, &["y", "Y"]);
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
            // pressKeySpec necesita los VK de win32 (el parse da los VK del Go)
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
        // Las UIA semánticas (get_app_state, press_element, set_element_value,
        // scroll_element) van con F8-II cuando el COM de UIA esté portado.
        NATIVE_TOOL_GET_APP_STATE | crate::agent::NATIVE_TOOL_PRESS_ELEMENT
        | crate::agent::NATIVE_TOOL_SET_ELEMENT_VALUE | crate::agent::NATIVE_TOOL_SCROLL_ELEMENT => {
            crate::agent::native_tools::tool_fail(&name_norm, "UIA no disponible todavía (F8-II).")
        }
        _ => crate::agent::native_tools::tool_fail(
            &name_norm,
            &format!("Herramienta de control desconocida: {name_norm}"),
        ),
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

// Las constantes de flags Win32 que el dispatch necesita (re-exportadas de win32).
const MOUSEEVENTF_LEFTDOWN: u32 = 0x0002;
const MOUSEEVENTF_LEFTUP: u32 = 0x0004;

'''
assert anchor in t, "tests anchor"
t = t.replace(anchor, dispatch + anchor, 1)
p.write_text(t, encoding="utf-8")
print("ok")
