import pathlib

# 1) Cargo.toml: windows-sys + png
c = pathlib.Path("crates/estarus/Cargo.toml")
ct = c.read_text(encoding="utf-8")
if "windows-sys" not in ct:
    ct = ct.replace(
        'ureq = { version = "2", default-features = false, features = ["json", "gzip", "tls"] }',
        'ureq = { version = "2", default-features = false, features = ["json", "gzip", "tls"] }\n'
        'windows-sys = { version = "0.52", features = [\n'
        '    "Win32_Foundation",\n'
        '    "Win32_Graphics_Gdi",\n'
        '    "Win32_UI_Input_KeyboardAndMouse",\n'
        '    "Win32_UI_WindowsAndMessaging",\n'
        '] }\n'
        'png = "0.17"',
    )
    c.write_text(ct, encoding="utf-8")

# 2) win32.rs: arreglar png_data_url duplicado
w = pathlib.Path("crates/estarus/src/agent/win32.rs")
wt = w.read_text(encoding="utf-8")
wt = wt.replace(
    '    format!("data:image/png;base64,{}", crate::base64_encode(&buf));\n'
    '    // El base64_encode de lib.rs devuelve String — composición directa.\n'
    '    Ok(format!("data:image/png;base64,{}", crate::base64_encode(&buf)))',
    '    Ok(format!("data:image/png;base64,{}", crate::base64_encode(&buf)))',
)
w.write_text(wt, encoding="utf-8")

# 3) computer_use.rs: paridad Go exacta
cu = pathlib.Path("crates/estarus/src/agent/computer_use.rs")
ct2 = cu.read_text(encoding="utf-8")

old_mods = (
    "pub fn vk_modifier_by_key_name(name: &str) -> Option<u16> {\n"
    '    match name.to_lowercase().as_str() {\n'
    '        "ctrl" | "control" => Some(0x11),\n'
    '        "alt" => Some(0x12),\n'
    '        "shift" => Some(0x10),\n'
    '        "win" | "windows" => Some(0x5B), // VK_LWIN\n'
    "        _ => None,\n"
    "    }\n"
    "}"
)
new_mods = (
    "pub fn vk_modifier_by_key_name(name: &str) -> Option<u16> {\n"
    '    match name.to_lowercase().as_str() {\n'
    '        "ctrl" | "control" => Some(0x11),\n'
    '        "alt" | "option" => Some(0x12),\n'
    '        "shift" => Some(0x10),\n'
    '        "win" | "windows" | "super" | "cmd" | "meta" => Some(0x5B), // VK_LWIN\n'
    "        _ => None,\n"
    "    }\n"
    "}"
)
assert old_mods in ct2, "mods"
ct2 = ct2.replace(old_mods, new_mods)

old_key_ext = (
    "pub fn key_requires_extended(name: &str) -> bool {\n"
    "    matches!(\n"
    '        name.to_lowercase().as_str(),\n'
    '        "left" | "leftarrow" | "arrowleft" | "right" | "rightarrow" | "arrowright"\n'
    '            | "up" | "uparrow" | "arrowup" | "down" | "downarrow" | "arrowdown"\n'
    '            | "home" | "end" | "pageup" | "pagedown" | "insert" | "delete" | "del"\n'
    "    )\n"
    "}"
)
new_key_ext = (
    "pub fn key_requires_extended(name: &str) -> bool {\n"
    "    matches!(\n"
    '        name.to_lowercase().as_str(),\n'
    '        "up" | "down" | "left" | "right"\n'
    '            | "home" | "end" | "pageup" | "pagedown" | "pgup" | "pgdn"\n'
    '            | "insert" | "delete" | "del"\n'
    '            | "enter" | "numlock" | "printscreen"\n'
    "    )\n"
    "}"
)
assert old_key_ext in ct2, "key_ext"
ct2 = ct2.replace(old_key_ext, new_key_ext)

old_parse = (
    "pub fn parse_key_press(spec: &str) -> Result<(Vec<u16>, String, u16), String> {\n"
    "    let spec = spec.trim().to_string();\n"
    "    if spec.is_empty() {\n"
    '        return Err("tecla vacía".to_string());\n'
    "    }\n"
    "    let mut mods: Vec<u16> = Vec::new();\n"
    "    let mut main = String::new();\n"
    "    let mut main_vk = 0u16;\n"
    "    for part in spec.split('+') {\n"
    "        let part = part.trim();\n"
    "        if part.is_empty() {\n"
    '            return Err(format!("composición inválida: {spec}"));\n'
    "        }\n"
    "        if let Some(vk) = vk_modifier_by_key_name(part) {\n"
    "            mods.push(vk);\n"
    "            continue;\n"
    "        }\n"
    "        match vk_by_name(part) {\n"
    "            Some(vk) => {\n"
    "                main = part.to_string();\n"
    "                main_vk = vk;\n"
    "            }\n"
    '            None => return Err(format!("tecla desconocida: {part}")),\n'
    "        }\n"
    "    }\n"
    "    if main.is_empty() || main_vk == 0 {\n"
    '        return Err(format!("sin tecla principal: {spec}"));\n'
    "    }\n"
    "    Ok((mods, main, main_vk))\n"
    "}"
)
new_parse = (
    "pub fn parse_key_press(spec: &str) -> Result<(Vec<u16>, String, u16), String> {\n"
    "    let spec = spec.trim().to_lowercase();\n"
    "    if spec.is_empty() {\n"
    '        return Err("tecla vacía".to_string());\n'
    "    }\n"
    "    let names: Vec<&str> = spec\n"
    "        .split('+')\n"
    "        .map(|p| p.trim())\n"
    "        .filter(|p| !p.is_empty())\n"
    "        .collect();\n"
    "    if names.is_empty() {\n"
    '        return Err("tecla vacía".to_string());\n'
    "    }\n"
    "    let mut mods: Vec<u16> = Vec::new();\n"
    "    for n in &names[..names.len() - 1] {\n"
    "        match vk_modifier_by_key_name(n) {\n"
    "            Some(vk) => mods.push(vk),\n"
    "            None => {\n"
    '                return Err(format!(\n'
    '                    "modificador desconocido: {n} (usa ctrl, alt, shift o win)"\n'
    "                ))\n"
    "            }\n"
    "        }\n"
    "    }\n"
    "    let main = names[names.len() - 1].to_string();\n"
    "    let Some(vk) = vk_by_name(&main) else {\n"
    '        return Err(format!("tecla desconocida: {main}"));\n'
    "    };\n"
    "    Ok((mods, main, vk))\n"
    "}"
)
assert old_parse in ct2, "parse"
ct2 = ct2.replace(old_parse, new_parse)

# quitar el trait ComputerUseExec (win32.rs no lo necesita)
ct2 = ct2.replace(
    "/// El seam de ejecución Win32 que conecta F8 (SendInput/GDI/UIA). El lazo\n"
    "/// despacha por nombre con este trait; cada herramienta devuelve su step.\n"
    "pub trait ComputerUseExec {\n"
    "    /// Ejecuta una herramienta de control por nombre con sus args JSON.\n"
    "    fn exec(&mut self, ctx: &TurnContext, name: &str, args_json: &str) -> estarus_rules::types::AgentToolStep;\n"
    "}\n\n",
    "",
)
ct2 = ct2.replace("\nuse super::turn_context::TurnContext;\n", "\n")
cu.write_text(ct2, encoding="utf-8")
print("ok")
