//! Capa semántica UIA (UI Automation 1.0, API plana de `UIAutomationCore.dll`),
//! port 1:1 de `computer_use_uia.go`: lee el árbol por `UiaNavigate` (Descendants,
//! Full) y da índices estables `eN` para actuar por elemento sin depender del
//! píxel. Las 4 tools semánticas (`get_app_state`, `press_element`,
//! `set_element_value`, `scroll_element`) van por detrás de este módulo. Las
//! llamadas van sobre las funciones tipadas de `windows-sys::Win32::UI::Accessibility`;
//! el parseo del SAFEARRAY/`ppRequestedData` replica el de Go (offsets crudos,
//! con endurecimiento de cabeceras).

#![allow(unsafe_code)]

use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::UI::Accessibility as uia;

// Propiedad y patrón IDs (los que soportamos; verificación con el Go).
const UIA_PROP_BOUNDS: i32 = 30001;
const UIA_PROP_CONTROL_TYPE: i32 = 30003;
const UIA_PROP_NAME: i32 = 30005;
const UIA_PROP_HAS_FOCUS: i32 = 30012;
const UIA_PROP_VALUE: i32 = 30045;
const UIA_PATTERN_INVOKE: i32 = 10000;
const UIA_PATTERN_VALUE: i32 = 10002;
const UIA_PATTERN_TOGGLE: i32 = 10015;
const UIA_PATTERN_EXPAND: i32 = 10005;
const UIA_PATTERN_SCROLL: i32 = 10004;
const UIA_PATTERN_SCR_ITEM: i32 = 10017;
const UIA_PATTERN_SEL_ITEM: i32 = 10010;
const UIA_PATTERN_WINDOW: i32 = 10009;

/// `uiaVariant` — VARIANT de 16 bytes (VT + reserves + unión de 8). Mismo layout
/// que `VARIANT` de windows-sys; lo usamos como vista para leer `VT`/`Data` en línea.
#[repr(C)]
#[derive(Clone, Copy)]
struct UiaVariant {
    vt: u16,
    _r1: u16,
    _r2: u16,
    _r3: u16,
    data: usize,
}

/// Un elemento leído del árbol (una fila de la lista de estado).
struct UiaElement {
    name: String,
    ctype: String,
    value: String,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    patterns: Vec<String>,
    focused: bool,
    node: isize,
}

/// Estado cacheado por `state_id` (nodos + marca de creación).
struct UiaState {
    created: std::time::Instant,
    elements: Vec<UiaElement>,
}

// Estado global (como el `sync.Mutex` + map del Go; anillo de 10 por LRU).
static UIA_STATES: OnceLock<Mutex<UiaStates>> = OnceLock::new();

struct UiaStates {
    map: std::collections::HashMap<String, UiaState>,
    seq: i32,
}

fn states() -> &'static Mutex<UiaStates> {
    UIA_STATES.get_or_init(|| {
        Mutex::new(UiaStates {
            map: std::collections::HashMap::new(),
            seq: 0,
        })
    })
}

fn store_state(st: UiaState) -> String {
    let mut guard = states().lock().unwrap_or_else(|e| e.into_inner());
    guard.seq += 1;
    let key = format!("s{}", guard.seq);
    const MAX: usize = 10;
    if guard.map.len() >= MAX {
        // LRU por `created`.
        let oldest = guard
            .map
            .iter()
            .min_by_key(|(_, v)| v.created)
            .map(|(k, _)| k.clone());
        if let Some(k) = oldest {
            if let Some(old) = guard.map.remove(&k) {
                for el in old.elements {
                    if el.node != 0 {
                        unsafe {
                            uia::UiaNodeRelease(el.node);
                        }
                    }
                }
            }
        }
    }
    guard.map.insert(key.clone(), st);
    key
}

/// Índice directo al nodo `eN` de un estado (nodo + nombre + tipo).
fn element_node(id: &str, idx: usize) -> Option<(isize, String, String)> {
    let guard = states().lock().unwrap_or_else(|e| e.into_inner());
    let st = guard.map.get(id)?;
    let el = st.elements.get(idx)?;
    Some((el.node, el.name.clone(), el.ctype.clone()))
}

// ---------------------------------------------------------------------------
// Lectura de props (UiaGetPropertyValue)
// ---------------------------------------------------------------------------

/// `uiaBstrToString`: BSTR con prefijo de longitud + UTF-16.
fn bstr_to_string(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe {
        let n = *(p as *const u32) as usize;
        if n == 0 || n > (1 << 24) {
            return String::new();
        }
        let chars = std::slice::from_raw_parts(p.add(2), n / 2);
        String::from_utf16_lossy(chars)
    }
}

fn get_prop(node: isize, prop: i32) -> Option<UiaVariant> {
    let mut v = UiaVariant {
        vt: 0,
        _r1: 0,
        _r2: 0,
        _r3: 0,
        data: 0,
    };
    let hr = unsafe { uia::UiaGetPropertyValue(node, prop, &mut v as *mut UiaVariant as *mut _) };
    if hr == 0 {
        Some(v)
    } else {
        None
    }
}

/// `uiaVariantText`: reduce un VARIANT a texto legible.
fn variant_text(v: UiaVariant) -> String {
    match v.vt {
        2 => format!("{}", v.data as i16),
        3 => format!("{}", v.data as i32),
        16 => format!("{}", (v.data as u8) as i8),
        17 => format!("{}", v.data as u16),
        19 | 20 => format!("{}", v.data as i64),
        13 => format!("{}", v.data as u8),
        11 => {
            if (v.data as u16) != 0 {
                "si".into()
            } else {
                "no".into()
            }
        }
        5 => {
            let bits = v.data as u64;
            format!("{}", f64::from_bits(bits))
        }
        4 => {
            let bits = (v.data & 0xFFFF_FFFF) as u32;
            format!("{}", f32::from_bits(bits))
        }
        8 => bstr_to_string(v.data as *const u16),
        _ => String::new(),
    }
}

/// `uiaIntFromVariant`: valor entero de las variants numéricas (en línea).
fn int_from_variant(v: UiaVariant) -> Option<i32> {
    match v.vt {
        2 => Some(v.data as i16 as i32),
        3 => Some(v.data as i32),
        16 => Some((v.data as u8) as i8 as i32),
        17 => Some(v.data as u16 as i32),
        19 | 20 => Some(v.data as i64 as i32),
        13 => Some(v.data as u8 as i32),
        11 => Some(if (v.data as u16) != 0 { 1 } else { 0 }),
        5 => Some(f64::from_bits(v.data as u64) as i32),
        _ => None,
    }
}

/// `uiaBoundsFromVariant` (VT 8197): [x,y,w,h] del SAFEARRAY de 4 doubles.
fn bounds_from_variant(v: UiaVariant) -> Option<(f64, f64, f64, f64)> {
    if v.vt != 8197 || v.data == 0 {
        return None;
    }
    let sa = v.data as *const u8;
    let parsed = sa_parse(sa)?;
    if parsed.pv.is_null() || parsed.n0 < 4 {
        return None;
    }
    unsafe {
        let x = *(parsed.pv as *const f64);
        let y = *((parsed.pv as *const u8).add(8) as *const f64);
        let w = *((parsed.pv as *const u8).add(16) as *const f64);
        let h = *((parsed.pv as *const u8).add(24) as *const f64);
        Some((x, y, w, h))
    }
}

/// Parseo de la cabecera de un SAFEARRAY (oaidl.h, x64) con endurecimiento.
struct SaInfo {
    cb_elements: u32,
    pv: *mut u8,
    n0: u32,
    n1: u32,
}

fn sa_parse(p: *const u8) -> Option<SaInfo> {
    if p.is_null() {
        return None;
    }
    unsafe {
        let cdims = (*(p as *const u16)) as u32;
        let cb_elements = *((p.add(4)) as *const u32);
        if !(8..=4096).contains(&cb_elements) {
            return None;
        }
        let pv = *((p.add(16)) as *const *mut u8);
        let n0 = *((p.add(24)) as *const u32);
        let n1 = if cdims == 2 {
            *((p.add(32)) as *const u32)
        } else {
            0
        };
        if pv.is_null() || n0 == 0 {
            return None;
        }
        Some(SaInfo {
            cb_elements,
            pv,
            n0,
            n1,
        })
    }
}

fn node_count(cdims_was_2: bool, n0: u32, n1: u32) -> u32 {
    if cdims_was_2 && n1 > 0 {
        n1
    } else {
        n0
    }
}

/// `uiaHeapPtr`: filtra palabras que parecen punteros del data.
fn heap_ptr(w: u64, base: usize) -> isize {
    if w == 0 || w & 3 != 0 {
        return 0;
    }
    const SPAN: u64 = 1 << 26;
    let b = base as u64;
    if b >= w && b - w <= SPAN {
        return w as isize;
    }
    if w >= b && w - b <= SPAN {
        return w as isize;
    }
    0
}

/// `uiaControlTypeName`: mapea los IDs corrientes.
fn control_type_name(id: i32) -> String {
    let s = match id {
        50000 => "button",
        50001 => "calendar",
        50002 => "combobox",
        50003 => "edit",
        50004 => "hyperlink",
        50005 => "image",
        50006 => "listitem",
        50007 => "list",
        50008 => "table",
        50010 => "text",
        50011 => "pane",
        50012 => "codeword",
        50018 => "tab",
        50019 => "tabitem",
        50020 => "text",
        50023 => "tree",
        50024 => "treeitem",
        50030 => "document",
        50032 => "window",
        50033 => "pane",
        50036 => "table",
        _ => return format!("{id}"),
    };
    s.to_string()
}

fn pattern_name(id: i32) -> &'static str {
    match id {
        UIA_PATTERN_INVOKE => "Invoke",
        UIA_PATTERN_VALUE => "Value",
        UIA_PATTERN_TOGGLE => "Toggle",
        UIA_PATTERN_EXPAND => "ExpandCollapse",
        UIA_PATTERN_SCROLL => "Scroll",
        UIA_PATTERN_SCR_ITEM => "ScrollItem",
        UIA_PATTERN_SEL_ITEM => "SelectionItem",
        UIA_PATTERN_WINDOW => "Window",
        _ => "",
    }
}

const PATTERN_IDS: [i32; 8] = [
    UIA_PATTERN_INVOKE,
    UIA_PATTERN_VALUE,
    UIA_PATTERN_TOGGLE,
    UIA_PATTERN_EXPAND,
    UIA_PATTERN_SCROLL,
    UIA_PATTERN_SCR_ITEM,
    UIA_PATTERN_SEL_ITEM,
    UIA_PATTERN_WINDOW,
];

/// `uiaHasPatterns`: sondea qué patrones tiene un nodo.
fn has_patterns(node: isize) -> Vec<String> {
    let mut out = Vec::new();
    for id in PATTERN_IDS {
        let mut hobj: isize = 0;
        let hr = unsafe { uia::UiaGetPatternProvider(node, id, &mut hobj) };
        if hr == 0 && hobj != 0 {
            out.push(pattern_name(id).to_string());
            unsafe {
                uia::UiaPatternRelease(hobj);
            }
        }
    }
    out
}

/// `uiaFirstNodeFromRecord`: primer valor que parezca nodo (probe GetProperty).
fn first_node_from_record(pv: *const u8, stride: usize) -> isize {
    for off in [8usize, 0] {
        if off + 8 > stride {
            continue;
        }
        let w = unsafe { *((pv.add(off)) as *const u64) };
        let h = heap_ptr(w, pv as usize);
        if h == 0 {
            continue;
        }
        let mut v = UiaVariant {
            vt: 0,
            _r1: 0,
            _r2: 0,
            _r3: 0,
            data: 0,
        };
        let hr = unsafe {
            uia::UiaGetPropertyValue(h, UIA_PROP_CONTROL_TYPE, &mut v as *mut _ as *mut _)
        };
        if hr == 0 {
            return h;
        }
    }
    0
}

/// `uiaRootNode`: la raíz con el arranque listo (3 intentos).
fn root_node() -> isize {
    for _ in 0..3 {
        let mut n: isize = 0;
        let hr = unsafe { uia::UiaGetRootNode(&mut n) };
        if hr == 0 && n != 0 {
            return n;
        }
    }
    0
}

/// `uiaTreeDepths`: profundidad por token de letra; `)` cierra nivel.
fn tree_depths(tree: &str) -> Vec<usize> {
    let mut depths = Vec::new();
    let mut d = 0usize;
    for r in tree.chars() {
        match r {
            ')' => {
                d = d.saturating_sub(1);
            }
            ' ' => {}
            _ => {
                depths.push(d);
                d += 1;
            }
        }
    }
    depths
}

// ---------------------------------------------------------------------------
// El request (UiaCacheRequest) — construido en cada call (los Vec viven en pila)
// ---------------------------------------------------------------------------

const PROPS: [i32; 5] = [
    UIA_PROP_NAME,
    UIA_PROP_CONTROL_TYPE,
    UIA_PROP_BOUNDS,
    UIA_PROP_HAS_FOCUS,
    UIA_PROP_VALUE,
];
const PATS: [i32; 8] = PATTERN_IDS;

/// `uiaRequest`: la condición True, scope Descendants(4), mode Full(1). Los
/// punteros apuntan a locales del caller (que no se mueven durante la call).
fn make_request(cond: &uia::UiaCondition) -> uia::UiaCacheRequest {
    uia::UiaCacheRequest {
        pViewCondition: cond as *const uia::UiaCondition as *mut uia::UiaCondition,
        Scope: uia::TreeScope_Descendants,
        pProperties: PROPS.as_ptr() as *mut i32,
        cProperties: PROPS.len() as i32,
        pPatterns: PATS.as_ptr() as *mut i32,
        cPatterns: PATS.len() as i32,
        automationElementMode: uia::AutomationElementMode_Full,
    }
}

// ---------------------------------------------------------------------------
// uiaReadElement
// ---------------------------------------------------------------------------

fn read_element(h: isize) -> UiaElement {
    let mut el = UiaElement {
        name: String::new(),
        ctype: String::new(),
        value: String::new(),
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
        patterns: Vec::new(),
        focused: false,
        node: h,
    };
    if let Some(v) = get_prop(h, UIA_PROP_NAME) {
        el.name = variant_text(v);
    }
    if let Some(v) = get_prop(h, UIA_PROP_CONTROL_TYPE) {
        if let Some(id) = int_from_variant(v) {
            el.ctype = control_type_name(id);
        }
    }
    if let Some(v) = get_prop(h, UIA_PROP_VALUE) {
        el.value = variant_text(v);
    }
    if let Some(v) = get_prop(h, UIA_PROP_BOUNDS) {
        if let Some((x, y, w, hh)) = bounds_from_variant(v) {
            el.x = x;
            el.y = y;
            el.w = w;
            el.h = hh;
        }
    }
    if let Some(v) = get_prop(h, UIA_PROP_HAS_FOCUS) {
        if int_from_variant(v) == Some(1) {
            el.focused = true;
        }
    }
    el.patterns = has_patterns(h);
    el
}

// ---------------------------------------------------------------------------
// Las 4 tools
// ---------------------------------------------------------------------------

fn tool_fail(name: &str, msg: &str) -> estarus_rules::types::AgentToolStep {
    crate::agent::native_tools::tool_fail(name, msg)
}

fn step(name: &str, title: &str, content: String) -> estarus_rules::types::AgentToolStep {
    estarus_rules::types::AgentToolStep {
        name: name.to_string(),
        title: title.to_string(),
        content,
        ..Default::default()
    }
}

/// `uiaGetAppState`: lee el árbol de la ventana (o del foco, o del punto).
pub fn get_app_state(
    args: &serde_json::Map<String, serde_json::Value>,
) -> estarus_rules::types::AgentToolStep {
    let name = crate::agent::computer_use::NATIVE_TOOL_GET_APP_STATE;
    let true_cond = uia::UiaCondition {
        ConditionType: uia::ConditionType_True,
    };
    let req = make_request(&true_cond);
    let req_ptr: *const uia::UiaCacheRequest = &req;
    let cond_ptr: *const uia::UiaCondition = &true_cond;

    let mut start: isize = 0;
    let px = crate::agent::native_tools::int_arg(args, -1, &["x", "X"]);
    let py = crate::agent::native_tools::int_arg(args, -1, &["y", "Y"]);
    if px >= 0 && py >= 0 {
        let mut data: *mut windows_sys::Win32::System::Com::SAFEARRAY = std::ptr::null_mut();
        let mut tree: *const u16 = std::ptr::null();
        unsafe {
            uia::UiaNodeFromPoint(
                px as f64,
                py as f64,
                req_ptr as *mut _,
                &mut data,
                &mut tree,
            );
        }
        if !data.is_null() {
            if let Some(sa) = sa_parse(data as *const u8) {
                start = first_node_from_record(sa.pv, 24);
            }
        }
    }
    if start == 0 {
        let hwnd = crate::agent::native_tools::int_arg(args, 0, &["window", "hwnd", "window_id"]);
        if hwnd != 0 {
            let mut h: isize = 0;
            let hr = unsafe { uia::UiaNodeFromHandle(hwnd as isize, &mut h) };
            if hr == 0 && h != 0 {
                start = h;
            }
        }
    }
    if start == 0 {
        let mut data: *mut windows_sys::Win32::System::Com::SAFEARRAY = std::ptr::null_mut();
        let mut tree: *const u16 = std::ptr::null();
        unsafe {
            uia::UiaNodeFromFocus(req_ptr as *mut _, &mut data, &mut tree);
        }
        if !data.is_null() {
            if let Some(sa) = sa_parse(data as *const u8) {
                start = first_node_from_record(sa.pv, 24);
            }
        }
    }
    if start == 0 {
        start = root_node();
    }
    if start == 0 {
        return tool_fail(
            name,
            "UIA nun devolvió raíz; tien el botón maestro activau?",
        );
    }

    // Walk del subárbol con un solo Navigate (FirstChild=3, Descendants).
    let mut data: *mut windows_sys::Win32::System::Com::SAFEARRAY = std::ptr::null_mut();
    let mut tree: *const u16 = std::ptr::null();
    unsafe {
        uia::UiaNavigate(
            start,
            uia::NavigateDirection_FirstChild,
            cond_ptr as *mut _,
            req_ptr as *mut _,
            &mut data,
            &mut tree,
        );
    }
    let tree_str = bstr_to_string(tree);
    let sa = sa_parse(data as *const u8);

    let mut els: Vec<UiaElement> = Vec::new();
    if let Some(sa) = sa.as_ref() {
        let stride = sa.cb_elements as usize;
        let cdims_was_2 = {
            let raw = data as *const u8;
            let cd = unsafe { *(raw as *const u16) } as u32;
            cd >= 2
        };
        let mut count = node_count(cdims_was_2, sa.n0, sa.n1);
        let depths = tree_depths(&tree_str);
        if !depths.is_empty() && (depths.len() as u32) < count {
            count = depths.len() as u32;
        }
        if count > 500 {
            count = 500;
        }
        // Cota por bytes reales del array.
        let total = {
            let mut t = sa.n0 as u64;
            if cdims_was_2 && sa.n1 > 0 {
                t *= sa.n1 as u64;
            }
            t
        };
        let max_bytes: u64 = if total != 0 && (sa.cb_elements as u64) > (1u64 << 62) / total {
            1u64 << 62
        } else {
            total * (sa.cb_elements as u64)
        };
        for i in 0..count {
            if (i as u64) * (stride as u64) + 16 > max_bytes {
                break;
            }
            let w = unsafe { *((sa.pv.add((i as usize) * stride + 8)) as *const u64) };
            let h = heap_ptr(w, sa.pv as usize);
            if h == 0 {
                break;
            }
            els.push(read_element(h));
        }
    }
    // Subárbol sin caché (nodo-folio): el origen vale como e0.
    if els.is_empty() && start != 0 {
        els.push(read_element(start));
    }
    if els.is_empty() {
        return step(
            name,
            "Estado de la pantalla",
            "Ensin elementus.".to_string(),
        );
    }
    let n = els.len();
    let id = store_state(UiaState {
        created: std::time::Instant::now(),
        elements: els,
    });

    let mut b = format!("state_id={id} elementos={n}\n");
    // Reconstruimos las filas desde el estado (una sola lectura del map).
    let guard = states().lock().unwrap_or_else(|e| e.into_inner());
    let st = guard.map.get(&id).unwrap();
    for (i, el) in st.elements.iter().enumerate() {
        let focus = if el.focused { " foco=si" } else { "" };
        b.push_str(&format!(
            "e{i} \"{}\" tipo={} bounds=({},{},{},{}) valor=\"{}\" patrones={}{}\n",
            el.name,
            el.ctype,
            round1(el.x),
            round1(el.y),
            round1(el.w),
            round1(el.h),
            el.value,
            el.patterns.join(","),
            focus
        ));
    }
    let content = b.trim_end().to_string();
    step(name, &format!("Estado UIA ({n})"), content)
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// `uiaPressElement`: activa el elemento i por su patrón.
pub fn press_element(
    args: &serde_json::Map<String, serde_json::Value>,
) -> estarus_rules::types::AgentToolStep {
    let name = crate::agent::NATIVE_TOOL_PRESS_ELEMENT;
    let state_id = estarus_rules::natives::string_arg(args, &["state_id"]);
    let idx = crate::agent::native_tools::int_arg(args, -1, &["index", "e"]);
    if idx < 0 {
        return tool_fail(
            name,
            "state_id o index nun concasen; vuelve a llamar a get_app_state.",
        );
    }
    let Some((node, _, _)) = element_node(&state_id, idx as usize) else {
        return tool_fail(
            name,
            "state_id o index nun concasen; vuelve a llamar a get_app_state.",
        );
    };
    if node == 0 {
        return tool_fail(name, "elemento ensin nodo.");
    }
    let mut tried: Vec<String> = Vec::new();
    if let Some(hobj) = pattern_for(node, UIA_PATTERN_INVOKE) {
        tried.push("Invoke".into());
        let hr = unsafe { uia::InvokePattern_Invoke(hobj) };
        unsafe { uia::UiaPatternRelease(hobj) };
        if hr == 0 {
            return step(name, "Pulsar elemento", format!("Invoke no e{idx}."));
        }
    }
    if let Some(hobj) = pattern_for(node, UIA_PATTERN_TOGGLE) {
        tried.push("Toggle".into());
        let hr = unsafe { uia::TogglePattern_Toggle(hobj) };
        unsafe { uia::UiaPatternRelease(hobj) };
        if hr == 0 {
            return step(name, "Pulsar elemento", format!("Toggle no e{idx}."));
        }
    }
    if let Some(hobj) = pattern_for(node, UIA_PATTERN_EXPAND) {
        tried.push("ExpandCollapse".into());
        let mut hr = unsafe { uia::ExpandCollapsePattern_Expand(hobj) };
        if hr != 0 {
            hr = unsafe { uia::ExpandCollapsePattern_Collapse(hobj) };
        }
        unsafe { uia::UiaPatternRelease(hobj) };
        if hr == 0 {
            return step(
                name,
                "Pulsar elemento",
                format!("ExpandCollapse no e{idx}."),
            );
        }
    }
    if let Some(hobj) = pattern_for(node, UIA_PATTERN_SEL_ITEM) {
        tried.push("SelectionItem".into());
        let hr = unsafe { uia::SelectionItemPattern_Select(hobj) };
        unsafe { uia::UiaPatternRelease(hobj) };
        if hr == 0 {
            return step(name, "Pulsar elemento", format!("Select no e{idx}."));
        }
    }
    tool_fail(
        name,
        &format!(
            "ensin patrón accionable pa no e{idx}; sondeaos: {}",
            tried.join(",")
        ),
    )
}

/// `uiaSetElementValue`: pone valor con el patrón Value.
pub fn set_element_value(
    args: &serde_json::Map<String, serde_json::Value>,
) -> estarus_rules::types::AgentToolStep {
    let name = crate::agent::NATIVE_TOOL_SET_ELEMENT_VALUE;
    let state_id = estarus_rules::natives::string_arg(args, &["state_id"]);
    let idx = crate::agent::native_tools::int_arg(args, -1, &["index", "e"]);
    let value = estarus_rules::natives::string_arg(args, &["value"]);
    if idx < 0 {
        return tool_fail(
            name,
            "state_id o index nun concasen; vuelve a llamar a get_app_state.",
        );
    }
    let Some((node, _, _)) = element_node(&state_id, idx as usize) else {
        return tool_fail(
            name,
            "state_id o index nun concasen; vuelve a llamar a get_app_state.",
        );
    };
    if let Some(hobj) = pattern_for(node, UIA_PATTERN_VALUE) {
        let pval: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
        let hr = unsafe { uia::ValuePattern_SetValue(hobj, pval.as_ptr()) };
        unsafe { uia::UiaPatternRelease(hobj) };
        if hr == 0 {
            return step(
                name,
                "Poner valor",
                format!("Value no e{idx} = \"{value}\"."),
            );
        }
    }
    tool_fail(name, &format!("el elemento no e{idx} nun aceuta Value."))
}

/// `uiaScrollElement`: ScrollItemIntoView o Scroll con amounts.
pub fn scroll_element(
    args: &serde_json::Map<String, serde_json::Value>,
) -> estarus_rules::types::AgentToolStep {
    let name = crate::agent::NATIVE_TOOL_SCROLL_ELEMENT;
    let state_id = estarus_rules::natives::string_arg(args, &["state_id"]);
    let idx = crate::agent::native_tools::int_arg(args, -1, &["index", "e"]);
    if idx < 0 {
        return tool_fail(
            name,
            "state_id o index nun concasen; vuelve a llamar a get_app_state.",
        );
    }
    let Some((node, _, _)) = element_node(&state_id, idx as usize) else {
        return tool_fail(
            name,
            "state_id o index nun concasen; vuelve a llamar a get_app_state.",
        );
    };
    if let Some(hobj) = pattern_for(node, UIA_PATTERN_SCR_ITEM) {
        let hr = unsafe { uia::ScrollItemPattern_ScrollIntoView(hobj) };
        unsafe { uia::UiaPatternRelease(hobj) };
        if hr == 0 {
            return step(name, "Scroll", format!("ScrollIntoView no e{idx}."));
        }
    }
    if let Some(hobj) = pattern_for(node, UIA_PATTERN_SCROLL) {
        let mut amt = uia::ScrollAmount_LargeIncrement;
        let n = crate::agent::native_tools::int_arg(args, -1, &["amount"]);
        if (0..=4).contains(&n) {
            amt = n;
        }
        let hr = unsafe { uia::ScrollPattern_Scroll(hobj, amt, amt) };
        unsafe { uia::UiaPatternRelease(hobj) };
        if hr == 0 {
            return step(name, "Scroll", format!("Scroll no e{idx} (amount {amt})."));
        }
    }
    tool_fail(name, &format!("el elemento no e{idx} nun soporta Scroll."))
}

fn pattern_for(node: isize, id: i32) -> Option<isize> {
    let mut hobj: isize = 0;
    let hr = unsafe { uia::UiaGetPatternProvider(node, id, &mut hobj) };
    if hr == 0 && hobj != 0 {
        Some(hobj)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_control_type_name() {
        assert_eq!(control_type_name(50000), "button");
        assert_eq!(control_type_name(50003), "edit");
        assert_eq!(control_type_name(50032), "window");
        assert_eq!(control_type_name(999999), "999999");
    }

    #[test]
    fn test_pattern_name() {
        assert_eq!(pattern_name(UIA_PATTERN_INVOKE), "Invoke");
        assert_eq!(pattern_name(UIA_PATTERN_SEL_ITEM), "SelectionItem");
        assert_eq!(pattern_name(-1), "");
    }

    #[test]
    fn test_tree_depths() {
        // "PP" → [0,1]; "(P)" → '(' push, 'P' push, ')' cierra; espacios ignorados.
        assert_eq!(tree_depths("PP"), vec![0, 1]);
        assert_eq!(tree_depths("(P)"), vec![0, 1]);
        assert_eq!(tree_depths("P P"), vec![0, 1]);
        assert_eq!(tree_depths(""), Vec::<usize>::new());
    }

    #[test]
    fn test_heap_ptr() {
        // Punteros plausibles (alineados, cerca de la base).
        assert_eq!(heap_ptr(0, 0x1000), 0);
        assert_eq!(heap_ptr(3, 0x1000), 0); // no alineado (w&3 != 0)
        assert_eq!(heap_ptr(0x1000, 0x1008), 0x1000);
        // Fuera del span → 0.
        assert_eq!(heap_ptr(1 << 40, 0x1000), 0);
    }

    #[test]
    fn test_round1() {
        assert_eq!(round1(10.24), 10.2);
        assert_eq!(round1(10.25), 10.3);
        assert_eq!(round1(0.0), 0.0);
    }
}
