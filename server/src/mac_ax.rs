//! In-process macOS Accessibility capture.
//!
//! The packaged app used to spawn `/usr/bin/python3`. Accessibility permission
//! is granted to a process, so turning on Cortex did nothing for that child.
//! Reading windows here makes Cortex.app itself the trusted client.

use crate::apps::is_app_allowed;
use crate::privacy::{check_window, PrivacyCheck};
use serde_json::Value;
use std::{
    collections::{HashSet, VecDeque},
    ffi::{CStr, CString},
    hash::{Hash, Hasher},
    io::{Read, Write},
    net::TcpStream,
    os::raw::{c_char, c_void},
    ptr,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Once,
    },
    thread,
    time::{Duration, Instant},
};

const UTF8: u32 = 0x0800_0100;

const SKIP_APPS: &[&str] = &[
    "finder",
    "system settings",
    "system preferences",
    "spotlight",
    "control center",
    "notificationcenter",
    "loginwindow",
    "dock",
    "screensaverengine",
    "activity monitor",
    "passwords",
    "keychain access",
    "cortex",
];

const SKIP_URL_PREFIXES: &[&str] = &[
    "http://127.0.0.1:14780",
    "http://localhost:14780",
    "chrome://",
    "brave://",
    "edge://",
    "arc://",
    "about:",
    "safari-resource://",
    "chrome-extension://",
];

const SKIP_ROLES: &[&str] = &[
    "AXToolbar",
    "AXTabGroup",
    "AXMenuBar",
    "AXMenu",
    "AXMenuItem",
    "AXScrollBar",
    "AXSplitter",
    "AXPopUpButton",
    "AXButton",
    "AXCheckBox",
    "AXRadioButton",
    "AXStatusBar",
];

const TEXT_ROLES: &[&str] = &["AXHeading", "AXStaticText", "AXTextArea"];

#[repr(C)]
struct DictKeyCalls {
    version: isize,
    retain: *const c_void,
    release: *const c_void,
    copy_description: *const c_void,
    equal: *const c_void,
    hash: *const c_void,
}

#[repr(C)]
struct DictValueCalls {
    version: isize,
    retain: *const c_void,
    release: *const c_void,
    copy_description: *const c_void,
    equal: *const c_void,
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> u8;
    fn AXUIElementCreateApplication(pid: i32) -> *mut c_void;
    fn AXUIElementCreateSystemWide() -> *mut c_void;
    fn AXUIElementCopyAttributeValue(
        element: *mut c_void,
        attribute: *const c_void,
        value: *mut *mut c_void,
    ) -> i32;
    fn AXUIElementGetPid(element: *mut c_void, pid: *mut i32) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFStringCreateWithCString(
        alloc: *const c_void,
        cstr: *const c_char,
        encoding: u32,
    ) -> *mut c_void;
    fn CFStringGetCString(
        string: *mut c_void,
        buffer: *mut c_char,
        buffer_size: isize,
        encoding: u32,
    ) -> u8;
    fn CFStringGetLength(string: *mut c_void) -> isize;
    fn CFGetTypeID(cf: *const c_void) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFArrayGetTypeID() -> usize;
    fn CFURLGetTypeID() -> usize;
    fn CFURLGetString(url: *mut c_void) -> *mut c_void;
    fn CFArrayGetCount(array: *mut c_void) -> isize;
    fn CFArrayGetValueAtIndex(array: *mut c_void, idx: isize) -> *mut c_void;
    fn CFRetain(cf: *const c_void) -> *const c_void;
    fn CFRelease(cf: *const c_void);
    fn CFDictionaryCreate(
        alloc: *const c_void,
        keys: *const *const c_void,
        values: *const *const c_void,
        num_values: isize,
        key_calls: *const DictKeyCalls,
        value_calls: *const DictValueCalls,
    ) -> *mut c_void;
    static kCFBooleanTrue: *const c_void;
    static kCFTypeDictionaryKeyCallBacks: DictKeyCalls;
    static kCFTypeDictionaryValueCallBacks: DictValueCalls;
}

#[link(name = "AppKit", kind = "framework")]
extern "C" {
    fn NSApplicationLoad() -> u8;
}

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *mut c_void;
    fn objc_msgSend();
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
    fn dispatch_async_f(
        queue: *mut c_void,
        context: *mut c_void,
        work: extern "C" fn(*mut c_void),
    );
    static _dispatch_main_q: u8;
}

struct Owned(*mut c_void);

impl Owned {
    fn new(ptr: *mut c_void) -> Option<Self> {
        if ptr.is_null() {
            None
        } else {
            Some(Self(ptr))
        }
    }

    fn ptr(&self) -> *mut c_void {
        self.0
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) }
            self.0 = ptr::null_mut();
        }
    }
}

struct Ax {
    focused_window: Owned,
    focused_element: Owned,
    title: Owned,
    role: Owned,
    value: Owned,
    selected_text: Owned,
    children: Owned,
    url: Owned,
}

impl Ax {
    fn new() -> Self {
        Self {
            focused_window: cfstr("AXFocusedWindow"),
            focused_element: cfstr("AXFocusedUIElement"),
            title: cfstr("AXTitle"),
            role: cfstr("AXRole"),
            value: cfstr("AXValue"),
            selected_text: cfstr("AXSelectedText"),
            children: cfstr("AXChildren"),
            url: cfstr("AXURL"),
        }
    }
}

fn cfstr(text: &str) -> Owned {
    let c = CString::new(text).unwrap_or_else(|_| CString::new("").unwrap());
    Owned(unsafe { CFStringCreateWithCString(ptr::null(), c.as_ptr(), UTF8) })
}

fn ensure_appkit() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe {
        NSApplicationLoad();
    });
}

pub fn is_trusted() -> bool {
    unsafe { AXIsProcessTrusted() != 0 }
}

pub fn prompt_for_trust() {
    unsafe {
        let queue = ptr::addr_of!(_dispatch_main_q) as *mut c_void;
        dispatch_async_f(queue, ptr::null_mut(), prompt_on_main);
    }
}

extern "C" fn prompt_on_main(_: *mut c_void) {
    unsafe {
        let key = cfstr("AXTrustedCheckOptionPrompt");
        let keys = [key.ptr() as *const c_void];
        let values = [kCFBooleanTrue];
        let dict = CFDictionaryCreate(
            ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            &kCFTypeDictionaryKeyCallBacks,
            &kCFTypeDictionaryValueCallBacks,
        );
        if !dict.is_null() {
            AXIsProcessTrustedWithOptions(dict);
            CFRelease(dict);
        }
    }
}

pub fn focus_process(pid: i32) {
    ensure_appkit();
    unsafe {
        let pool = objc_autoreleasePoolPush();
        let cls = objc_getClass(c"NSRunningApplication".as_ptr());
        if !cls.is_null() {
            let app = msg_id_i32(
                cls,
                sel_registerName(c"runningApplicationWithProcessIdentifier:".as_ptr()),
                pid,
            );
            if !app.is_null() {
                // NSApplicationActivateAllWindows | NSApplicationActivateIgnoringOtherApps
                msg_void_u64(
                    app,
                    sel_registerName(c"activateWithOptions:".as_ptr()),
                    3,
                );
            }
        }
        objc_autoreleasePoolPop(pool);
    }
}

pub fn run_loop(server_url: String, stop: Arc<AtomicBool>) {
    let ax = Ax::new();
    let mut rules = Vec::new();
    let mut mode = "all".to_string();
    let mut allowed = Vec::new();
    let mut last_sig: Option<Sig> = None;
    let mut last_refresh = Instant::now() - Duration::from_secs(60);

    while !stop.load(Ordering::Relaxed) {
        if last_refresh.elapsed() >= Duration::from_secs(15) {
            if let Some(next) = fetch_rules(&server_url) {
                rules = next;
            }
            if let Some((next_mode, next_allowed)) = fetch_apps(&server_url) {
                mode = next_mode;
                allowed = next_allowed;
            }
            last_refresh = Instant::now();
        }
        match poll_once(&ax, &server_url, &rules, &mode, &allowed, last_sig.take()) {
            Ok(sig) => last_sig = sig,
            Err(err) => tracing::warn!(%err, "capture poll failed"),
        }
        for _ in 0..40 {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Sig {
    app: String,
    title: String,
    digest: u64,
}

fn poll_once(
    ax: &Ax,
    server_url: &str,
    rules: &[String],
    mode: &str,
    allowed: &[String],
    last_sig: Option<Sig>,
) -> Result<Option<Sig>, String> {
    let Some((app_name, pid)) = frontmost_app() else {
        return Ok(last_sig);
    };
    if skip_app(&app_name) {
        return Ok(last_sig);
    }
    if !is_app_allowed(&app_name, mode, allowed) {
        return Ok(Some(Sig {
            app: app_name,
            title: String::new(),
            digest: 0,
        }));
    }
    if matches!(
        check_window(&app_name, "", rules),
        PrivacyCheck::Blocked { .. }
    ) {
        return Ok(last_sig);
    }

    let (window_title, url, blocks) = read_window(ax, pid);
    if ignored_window(&app_name, &window_title, &url) {
        return Ok(last_sig);
    }
    if blocked_content(&app_name, &window_title, &url, rules) {
        return Ok(last_sig);
    }

    let clean_title = clean_window_title(&window_title);
    let title = if clean_title.is_empty() {
        window_title
    } else {
        clean_title
    };
    let mut parts = Vec::new();
    if !title.is_empty() {
        parts.push(title.clone());
    }
    parts.extend(blocks);
    let text = parts.join("\n");
    let text = text.trim();
    if text.len() < 25 {
        return Ok(last_sig);
    }
    let clipped: String = text.chars().take(3500).collect();
    let digest = digest(&clipped);
    let sig = Sig {
        app: app_name.clone(),
        title: title.clone(),
        digest,
    };
    if last_sig.as_ref() == Some(&sig) {
        return Ok(last_sig);
    }

    let source_url = if url.starts_with("http://") || url.starts_with("https://") {
        Some(url)
    } else {
        None
    };
    let payload = serde_json::json!({
        "app_name": app_name,
        "window_title": title,
        "text": clipped,
        "source_url": source_url,
        "source": "watcher",
    });
    http_json(server_url, "POST", "/api/capture", Some(&payload.to_string()))?;
    Ok(Some(sig))
}

fn frontmost_app() -> Option<(String, i32)> {
    ensure_appkit();
    unsafe {
        let system = Owned::new(AXUIElementCreateSystemWide())?;
        let app = copy_attr(system.ptr(), cfstr("AXFocusedApplication").ptr())?;
        let mut pid = 0i32;
        if AXUIElementGetPid(app.ptr(), &mut pid) != 0 || pid <= 0 {
            return None;
        }
        let name = localized_name(pid)?;
        if name.is_empty() {
            None
        } else {
            Some((name, pid))
        }
    }
}

fn localized_name(pid: i32) -> Option<String> {
    unsafe {
        let pool = objc_autoreleasePoolPush();
        let cls = objc_getClass(c"NSRunningApplication".as_ptr());
        let name = if cls.is_null() {
            None
        } else {
            let app = msg_id_i32(
                cls,
                sel_registerName(c"runningApplicationWithProcessIdentifier:".as_ptr()),
                pid,
            );
            if app.is_null() {
                None
            } else {
                let ns = msg_id(
                    app,
                    sel_registerName(c"localizedName".as_ptr()),
                );
                ns_string(ns)
            }
        };
        objc_autoreleasePoolPop(pool);
        name
    }
}

fn ns_string(ns: *mut c_void) -> Option<String> {
    if ns.is_null() {
        return None;
    }
    unsafe {
        let ptr = msg_cstr(ns, sel_registerName(c"UTF8String".as_ptr()));
        if ptr.is_null() {
            None
        } else {
            Some(CStr::from_ptr(ptr).to_string_lossy().into_owned())
        }
    }
}

fn read_window(ax: &Ax, pid: i32) -> (String, String, Vec<String>) {
    let Some(app) = Owned::new(unsafe { AXUIElementCreateApplication(pid) }) else {
        return (String::new(), String::new(), Vec::new());
    };
    let Some(win) = copy_attr(app.ptr(), ax.focused_window.ptr()) else {
        return (String::new(), String::new(), Vec::new());
    };
    let title = copy_string(win.ptr(), ax.title.ptr())
        .unwrap_or_default()
        .trim()
        .to_string();
    let mut blocks = Vec::new();
    let mut seen = HashSet::new();
    let started = Instant::now();

    if let Some(focused) = copy_attr(app.ptr(), ax.focused_element.ptr()) {
        if let Some(sel) = copy_string(focused.ptr(), ax.selected_text.ptr()) {
            push_block(&mut blocks, &mut seen, &sel, 4);
        }
        let role = copy_string(focused.ptr(), ax.role.ptr()).unwrap_or_default();
        if role == "AXTextArea" || role == "AXWebArea" {
            if let Some(val) = copy_string(focused.ptr(), ax.value.ptr()) {
                let clipped: String = val.chars().take(2500).collect();
                push_block(&mut blocks, &mut seen, &clipped, 16);
            }
        }
    }

    let mut url = String::new();
    let mut web_area = None;
    let mut queue = VecDeque::from([(win, 0i32)]);
    let mut visited = 0usize;
    while let Some((node, depth)) = queue.pop_front() {
        if visited >= 450 || started.elapsed() > Duration::from_millis(350) {
            break;
        }
        visited += 1;
        let role = copy_string(node.ptr(), ax.role.ptr()).unwrap_or_default();
        if role == "AXWebArea" {
            url = copy_string(node.ptr(), ax.url.ptr())
                .unwrap_or_default()
                .trim()
                .to_string();
            web_area = Some(node);
            queue.clear();
            break;
        }
        if TEXT_ROLES.contains(&role.as_str()) {
            let min_len = if role == "AXHeading" { 6 } else { 16 };
            let val = copy_string(node.ptr(), ax.value.ptr())
                .or_else(|| copy_string(node.ptr(), ax.title.ptr()));
            if let Some(val) = val {
                push_block(&mut blocks, &mut seen, &val, min_len);
            }
        }
        if depth < 16 && !SKIP_ROLES.contains(&role.as_str()) {
            enqueue_children(ax, node.ptr(), depth, 60, &mut queue);
        }
    }

    if let Some(web) = web_area {
        if SKIP_URL_PREFIXES.iter().any(|p| url.to_lowercase().starts_with(p)) {
            return (title, url, blocks);
        }
        blocks.clear();
        seen.clear();
        if let Some(focused) = copy_attr(app.ptr(), ax.focused_element.ptr()) {
            if let Some(sel) = copy_string(focused.ptr(), ax.selected_text.ptr()) {
                push_block(&mut blocks, &mut seen, &sel, 4);
            }
        }
        let mut wqueue = VecDeque::from([(web, 0i32)]);
        let mut wvisited = 0usize;
        while let Some((node, depth)) = wqueue.pop_front() {
            let used: usize = blocks.iter().map(String::len).sum();
            if wvisited >= 450
                || started.elapsed() > Duration::from_millis(600)
                || used >= 3200
            {
                break;
            }
            wvisited += 1;
            let role = copy_string(node.ptr(), ax.role.ptr()).unwrap_or_default();
            if TEXT_ROLES.contains(&role.as_str()) {
                let min_len = if role == "AXHeading" { 6 } else { 16 };
                let val = copy_string(node.ptr(), ax.value.ptr())
                    .or_else(|| copy_string(node.ptr(), ax.title.ptr()));
                if let Some(val) = val {
                    push_block(&mut blocks, &mut seen, &val, min_len);
                }
            }
            if depth < 20 && !SKIP_ROLES.contains(&role.as_str()) {
                enqueue_children(ax, node.ptr(), depth, 80, &mut wqueue);
            }
        }
    }

    (title, url, blocks)
}

fn enqueue_children(ax: &Ax, node: *mut c_void, depth: i32, cap: isize, queue: &mut VecDeque<(Owned, i32)>) {
    let Some(children) = copy_attr(node, ax.children.ptr()) else {
        return;
    };
    unsafe {
        if CFGetTypeID(children.ptr()) != CFArrayGetTypeID() {
            return;
        }
        let count = CFArrayGetCount(children.ptr()).min(cap);
        for i in 0..count {
            let child = CFArrayGetValueAtIndex(children.ptr(), i);
            if child.is_null() {
                continue;
            }
            CFRetain(child);
            if let Some(owned) = Owned::new(child) {
                queue.push_back((owned, depth + 1));
            }
        }
    }
}

fn push_block(blocks: &mut Vec<String>, seen: &mut HashSet<String>, raw: &str, min_len: usize) {
    for line in raw.split('\n') {
        let cleaned = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if cleaned.len() >= min_len && seen.insert(cleaned.clone()) {
            blocks.push(cleaned);
        }
    }
}

fn copy_attr(element: *mut c_void, attr: *mut c_void) -> Option<Owned> {
    unsafe {
        let mut out: *mut c_void = ptr::null_mut();
        let err = AXUIElementCopyAttributeValue(element, attr, &mut out);
        if err != 0 {
            None
        } else {
            Owned::new(out)
        }
    }
}

fn copy_string(element: *mut c_void, attr: *mut c_void) -> Option<String> {
    let owned = copy_attr(element, attr)?;
    cf_to_string(owned.ptr(), 20_000)
}

fn cf_to_string(mut reference: *mut c_void, max_len: isize) -> Option<String> {
    if reference.is_null() {
        return None;
    }
    unsafe {
        let mut tid = CFGetTypeID(reference);
        if tid == CFURLGetTypeID() {
            reference = CFURLGetString(reference);
            if reference.is_null() {
                return None;
            }
            tid = CFGetTypeID(reference);
        }
        if tid != CFStringGetTypeID() {
            return None;
        }
        let length = CFStringGetLength(reference);
        if length <= 0 || length > max_len {
            return None;
        }
        let mut buf = vec![0u8; (length as usize) * 4 + 1];
        let ok = CFStringGetCString(
            reference,
            buf.as_mut_ptr() as *mut c_char,
            buf.len() as isize,
            UTF8,
        );
        if ok == 0 {
            return None;
        }
        let end = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
        Some(String::from_utf8_lossy(&buf[..end]).into_owned())
    }
}

fn skip_app(name: &str) -> bool {
    SKIP_APPS.contains(&name.trim().to_lowercase().as_str())
}

fn ignored_window(app_name: &str, window_title: &str, url: &str) -> bool {
    let title = window_title.trim().to_lowercase();
    let url = url.trim().to_lowercase();
    if skip_app(app_name) {
        return true;
    }
    if SKIP_URL_PREFIXES.iter().any(|p| url.starts_with(p)) {
        return true;
    }
    title == "cortex" || title.starts_with("cortex —") || title.starts_with("cortex -")
}

fn blocked_content(app: &str, title: &str, url: &str, rules: &[String]) -> bool {
    matches!(check_window(app, title, rules), PrivacyCheck::Blocked { .. })
        || matches!(check_window(app, url, rules), PrivacyCheck::Blocked { .. })
}

fn clean_window_title(title: &str) -> String {
    const BROWSERS: &[&str] = &[
        "Brave",
        "Google Chrome",
        "Safari",
        "Arc",
        "Mozilla Firefox",
        "Microsoft Edge",
    ];
    let mut text = title.trim().to_string();
    for browser in BROWSERS {
        let marker = format!(" - {browser}");
        if let Some(idx) = text.rfind(&marker) {
            let rest = &text[idx + marker.len()..];
            if rest.is_empty() || rest.starts_with(" - ") {
                text = text[..idx].trim().to_string();
            }
        }
    }
    text
}

fn digest(text: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

fn fetch_rules(server_url: &str) -> Option<Vec<String>> {
    let body = http_json(server_url, "GET", "/api/privacy", None).ok()?;
    let json: Value = serde_json::from_str(&body).ok()?;
    Some(
        json.get("blocked_rules")?
            .as_array()?
            .iter()
            .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
            .filter(|s| !s.is_empty())
            .collect(),
    )
}

fn fetch_apps(server_url: &str) -> Option<(String, Vec<String>)> {
    let body = http_json(server_url, "GET", "/api/apps", None).ok()?;
    let json: Value = serde_json::from_str(&body).ok()?;
    let mode = json
        .get("capture_mode")?
        .as_str()
        .unwrap_or("all")
        .to_string();
    let allowed = json
        .get("allowed_apps")?
        .as_array()?
        .iter()
        .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
        .filter(|s| !s.is_empty())
        .collect();
    Some((mode, allowed))
}

fn http_json(server_url: &str, method: &str, path: &str, body: Option<&str>) -> Result<String, String> {
    let rest = server_url
        .trim_end_matches('/')
        .trim_start_matches("http://");
    let (host, port) = rest.split_once(':').unwrap_or((rest, "80"));
    let port: u16 = port
        .parse()
        .map_err(|_| format!("bad server url {server_url}"))?;
    let mut stream = TcpStream::connect((host, port)).map_err(|e| e.to_string())?;
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .ok();
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .ok();
    let body = body.unwrap_or("");
    let header = if method == "GET" {
        format!("GET {path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n")
    } else {
        format!(
            "POST {path} HTTP/1.1\r\nHost: {host}:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    };
    stream
        .write_all(header.as_bytes())
        .map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&buf);
    let (head, payload) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| "capture request returned an incomplete response".to_string())?;
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("0");
    if !status.starts_with('2') {
        return Err(format!("capture request failed ({status})"));
    }
    Ok(payload.to_string())
}

unsafe fn msg_id(recv: *mut c_void, sel: *mut c_void) -> *mut c_void {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
        std::mem::transmute(objc_msgSend as *const ());
    f(recv, sel)
}

unsafe fn msg_id_i32(recv: *mut c_void, sel: *mut c_void, arg: i32) -> *mut c_void {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void, i32) -> *mut c_void =
        std::mem::transmute(objc_msgSend as *const ());
    f(recv, sel, arg)
}

unsafe fn msg_cstr(recv: *mut c_void, sel: *mut c_void) -> *const c_char {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *const c_char =
        std::mem::transmute(objc_msgSend as *const ());
    f(recv, sel)
}

unsafe fn msg_void_u64(recv: *mut c_void, sel: *mut c_void, arg: u64) {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void, u64) -> *mut c_void =
        std::mem::transmute(objc_msgSend as *const ());
    f(recv, sel, arg);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_browser_suffix_from_window_title() {
        assert_eq!(
            clean_window_title("Attention Is All You Need - Google Chrome"),
            "Attention Is All You Need"
        );
    }

    #[test]
    fn ignores_cortex_and_system_chrome() {
        assert!(ignored_window("Cortex", "Cortex", ""));
        assert!(ignored_window("Safari", "Inbox", "http://127.0.0.1:14780/"));
        assert!(!ignored_window("Safari", "Transformers", "https://example.com"));
    }
}
