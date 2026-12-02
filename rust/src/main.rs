#![allow(non_camel_case_types, non_snake_case, dead_code)]

use std::collections::HashSet;
use std::env;
use std::ffi::{c_char, c_double, c_float, c_int, c_long, c_void, CStr, CString};
use std::fs::{self};
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::mem;
use std::os::unix::fs::PermissionsExt;
use std::process::{self, Command};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// MARK: - Core Types & FFI Declarations

type Id = *mut c_void;
type Sel = *mut c_void;
type Class = *mut c_void;
type CFTypeRef = *const c_void;
type CFStringRef = *const c_void;
type CFArrayRef = *const c_void;
type CFDictionaryRef = *const c_void;
type CFNumberRef = *const c_void;
type CFDataRef = *const c_void;
type CFBooleanRef = *const c_void;
type CFURLRef = *const c_void;
type CFAllocatorRef = *const c_void;
type AXUIElementRef = *const c_void;
type AXValueRef = *const c_void;
type CGEventRef = *mut c_void;
type CGEventSourceRef = *mut c_void;
type AXError = i32;
type Boolean = u8;

const K_AX_ERROR_SUCCESS: AXError = 0;
const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const K_CF_NUMBER_SINT32_TYPE: i32 = 3;
const K_CF_NUMBER_FLOAT64_TYPE: i32 = 6;
const K_AX_VALUE_CGPOINT_TYPE: u32 = 1;
const K_AX_VALUE_CGSIZE_TYPE: u32 = 2;

const K_CG_WINDOW_LIST_OPTION_ON_SCREEN_ONLY: u32 = 1 << 0;
const K_CG_WINDOW_LIST_EXCLUDE_DESKTOP_ELEMENTS: u32 = 1 << 4;
const K_CG_EVENT_SOURCE_STATE_COMBINED_SESSION: i32 = 0;
const K_CG_EVENT_SOURCE_STATE_PRIVATE: i32 = -1;
const K_CG_HID_EVENT_TAP: u32 = 0;
const K_CG_MOUSE_BUTTON_LEFT: u32 = 0;
const K_CG_EVENT_LEFT_MOUSE_DOWN: u32 = 1;
const K_CG_EVENT_LEFT_MOUSE_UP: u32 = 2;
const K_CG_EVENT_MOUSE_MOVED: u32 = 5;
const K_CG_EVENT_RIGHT_MOUSE_DOWN: u32 = 3;
const K_CG_EVENT_KEY_DOWN: u32 = 10;
const K_CG_EVENT_SCROLL_WHEEL: u32 = 22;
const K_CG_SCROLL_EVENT_UNIT_LINE: u32 = 1;

const K_CG_EVENT_FLAG_MASK_SHIFT: u64 = 0x0002_0000;
const K_CG_EVENT_FLAG_MASK_CONTROL: u64 = 0x0004_0000;
const K_CG_EVENT_FLAG_MASK_ALTERNATE: u64 = 0x0008_0000;
const K_CG_EVENT_FLAG_MASK_COMMAND: u64 = 0x0010_0000;

const LOCK_EX: c_int = 2;
const LOCK_NB: c_int = 4;
const LOCK_UN: c_int = 8;
const O_CREAT: c_int = 0x0200;
const O_RDWR: c_int = 0x0002;
const SIGINT: c_int = 2;
const SIGHUP: c_int = 1;
const SIGTERM: c_int = 15;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct CGPoint {
    x: c_double,
    y: c_double,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct CGSize {
    width: c_double,
    height: c_double,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

impl CGRect {
    fn mid_x(&self) -> f64 {
        self.origin.x + self.size.width / 2.0
    }
    fn mid_y(&self) -> f64 {
        self.origin.y + self.size.height / 2.0
    }
    fn contains(&self, pt: CGPoint) -> bool {
        pt.x >= self.origin.x
            && pt.x <= self.origin.x + self.size.width
            && pt.y >= self.origin.y
            && pt.y <= self.origin.y + self.size.height
    }
}

extern "C" {
    static kCFBooleanTrue: CFBooleanRef;

    fn CFRelease(cf: CFTypeRef);
    fn CFRetain(cf: CFTypeRef) -> CFTypeRef;
    fn CFEqual(cf1: CFTypeRef, cf2: CFTypeRef) -> Boolean;
    fn CFGetTypeID(cf: CFTypeRef) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFBooleanGetTypeID() -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFArrayGetTypeID() -> usize;
    fn CFBooleanGetValue(b: CFBooleanRef) -> Boolean;
    fn CFStringCreateWithCString(alloc: CFAllocatorRef, c_str: *const c_char, enc: u32) -> CFStringRef;
    fn CFStringGetCString(the_string: CFStringRef, buffer: *mut c_char, buffer_size: c_long, enc: u32) -> Boolean;
    fn CFStringGetLength(the_string: CFStringRef) -> c_long;
    fn CFArrayGetCount(the_array: CFArrayRef) -> c_long;
    fn CFArrayGetValueAtIndex(the_array: CFArrayRef, idx: c_long) -> *const c_void;
    fn CFDictionaryGetValue(the_dict: CFDictionaryRef, key: *const c_void) -> *const c_void;
    fn CFNumberGetValue(number: CFNumberRef, the_type: i32, value_ptr: *mut c_void) -> Boolean;
    fn CFDataGetLength(the_data: CFDataRef) -> c_long;
    fn CFDataGetBytes(the_data: CFDataRef, range_loc: c_long, range_len: c_long, buffer: *mut u8);

    fn AXIsProcessTrusted() -> Boolean;
    fn AXUIElementCreateApplication(pid: i32) -> AXUIElementRef;
    fn AXUIElementGetPid(element: AXUIElementRef, pid: *mut i32) -> AXError;
    fn AXUIElementSetMessagingTimeout(element: AXUIElementRef, timeout_in_seconds: c_float) -> AXError;
    fn AXUIElementCopyAttributeValue(element: AXUIElementRef, attribute: CFStringRef, value: *mut CFTypeRef) -> AXError;
    fn AXUIElementSetAttributeValue(element: AXUIElementRef, attribute: CFStringRef, value: CFTypeRef) -> AXError;
    fn AXUIElementPerformAction(element: AXUIElementRef, action: CFStringRef) -> AXError;
    fn AXValueGetTypeID() -> usize;
    fn AXValueGetValue(value: AXValueRef, the_type: u32, value_ptr: *mut c_void) -> Boolean;

    fn CGWindowListCopyWindowInfo(option: u32, relative_to_window: u32) -> CFArrayRef;
    fn CGMainDisplayID() -> u32;
    fn CGGetActiveDisplayList(max_displays: u32, active_displays: *mut u32, display_count: *mut u32) -> i32;
    fn CGDisplayBounds(display: u32) -> CGRect;
    fn CGPreflightScreenCaptureAccess() -> Boolean;
    fn CGEventSourceCreate(state_id: i32) -> CGEventSourceRef;
    fn CGEventSourceSetLocalEventsSuppressionInterval(source: CGEventSourceRef, seconds: c_double);
    fn CGEventSourceSecondsSinceLastEventType(state_id: i32, event_type: u32) -> c_double;
    fn CGEventSourceFlagsState(state_id: i32) -> u64;
    fn CGEventCreate(source: CGEventSourceRef) -> CGEventRef;
    fn CGEventGetLocation(event: CGEventRef) -> CGPoint;
    fn CGEventCreateMouseEvent(source: CGEventSourceRef, mouse_type: u32, cursor_pos: CGPoint, mouse_button: u32) -> CGEventRef;
    fn CGEventCreateKeyboardEvent(source: CGEventSourceRef, virtual_key: u16, key_down: bool) -> CGEventRef;
    fn CGEventCreateScrollWheelEvent2(source: CGEventSourceRef, units: u32, wheel_count: u32, wheel1: i32, wheel2: i32, wheel3: i32) -> CGEventRef;
    fn CGEventSetLocation(event: CGEventRef, location: CGPoint);
    fn CGEventSetFlags(event: CGEventRef, flags: u64);
    fn CGEventPost(tap: u32, event: CGEventRef);
    fn CGEventPostToPid(pid: i32, event: CGEventRef);
    fn CGWarpMouseCursorPosition(new_cursor_position: CGPoint) -> i32;
    fn CGAssociateMouseAndMouseCursorPosition(connected: i32) -> i32;

    fn objc_getClass(name: *const c_char) -> Class;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_msgSend();
    #[cfg(target_arch = "x86_64")]
    fn objc_msgSend_stret();

    fn open(path: *const c_char, oflag: c_int, ...) -> c_int;
    fn close(fd: c_int) -> c_int;
    fn unlink(path: *const c_char) -> c_int;
    fn flock(fd: c_int, operation: c_int) -> c_int;
    fn signal(sig: c_int, handler: extern "C" fn(c_int)) -> *const c_void;
    fn _exit(status: c_int) -> !;
}

// MARK: - Exit Codes (parity with macaxctl Swift CLI)

#[repr(i32)]
#[derive(Clone, Copy)]
enum ExitCode {
    Ok = 0,
    Error = 1,
    NotFound = 2,
    CaptureOrPerm = 3,
    FocusFailed = 4,
    LockTimeout = 11,
    UserActive = 12,
    Uncertain = 13,
    PolicyBlocked = 14,
    ConfirmationRequired = 15,
}

// MARK: - Objective-C & CoreFoundation Helpers

#[inline]
unsafe fn cls(name: &str) -> Class {
    let c = CString::new(name).unwrap();
    objc_getClass(c.as_ptr())
}

#[inline]
unsafe fn sel(name: &str) -> Sel {
    let c = CString::new(name).unwrap();
    sel_registerName(c.as_ptr())
}

#[inline]
unsafe fn msg_id(obj: Id, s: Sel) -> Id {
    let f: unsafe extern "C" fn(Id, Sel) -> Id = mem::transmute(objc_msgSend as *const c_void);
    f(obj, s)
}

#[inline]
unsafe fn msg_id_id(obj: Id, s: Sel, a: Id) -> Id {
    let f: unsafe extern "C" fn(Id, Sel, Id) -> Id = mem::transmute(objc_msgSend as *const c_void);
    f(obj, s, a)
}

#[inline]
unsafe fn msg_id_id_id(obj: Id, s: Sel, a: Id, b: Id) -> Id {
    let f: unsafe extern "C" fn(Id, Sel, Id, Id) -> Id = mem::transmute(objc_msgSend as *const c_void);
    f(obj, s, a, b)
}

#[inline]
unsafe fn msg_usize(obj: Id, s: Sel) -> usize {
    let f: unsafe extern "C" fn(Id, Sel) -> usize = mem::transmute(objc_msgSend as *const c_void);
    f(obj, s)
}

#[inline]
unsafe fn msg_isize(obj: Id, s: Sel) -> isize {
    let f: unsafe extern "C" fn(Id, Sel) -> isize = mem::transmute(objc_msgSend as *const c_void);
    f(obj, s)
}

#[inline]
unsafe fn msg_i32(obj: Id, s: Sel) -> i32 {
    let f: unsafe extern "C" fn(Id, Sel) -> i32 = mem::transmute(objc_msgSend as *const c_void);
    f(obj, s)
}

#[inline]
unsafe fn msg_bool(obj: Id, s: Sel) -> bool {
    let f: unsafe extern "C" fn(Id, Sel) -> u8 = mem::transmute(objc_msgSend as *const c_void);
    f(obj, s) != 0
}

#[inline]
unsafe fn msg_id_usize(obj: Id, s: Sel, idx: usize) -> Id {
    let f: unsafe extern "C" fn(Id, Sel, usize) -> Id = mem::transmute(objc_msgSend as *const c_void);
    f(obj, s, idx)
}

#[inline]
unsafe fn msg_void(obj: Id, s: Sel) {
    let f: unsafe extern "C" fn(Id, Sel) = mem::transmute(objc_msgSend as *const c_void);
    f(obj, s);
}

#[inline]
unsafe fn msg_rect(obj: Id, s: Sel) -> CGRect {
    #[cfg(target_arch = "x86_64")]
    {
        let mut out = CGRect::default();
        let f: unsafe extern "C" fn(*mut CGRect, Id, Sel) = mem::transmute(objc_msgSend_stret as *const c_void);
        f(&mut out, obj, s);
        out
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let f: unsafe extern "C" fn(Id, Sel) -> CGRect = mem::transmute(objc_msgSend as *const c_void);
        f(obj, s)
    }
}

unsafe fn nsstring(s: &str) -> Id {
    let c = CString::new(s).unwrap_or_else(|_| CString::new("").unwrap());
    let f: unsafe extern "C" fn(Id, Sel, *const c_char) -> Id = mem::transmute(objc_msgSend as *const c_void);
    f(cls("NSString"), sel("stringWithUTF8String:"), c.as_ptr())
}

unsafe fn from_nsstring(ns: Id) -> String {
    if ns.is_null() {
        return String::new();
    }
    let f: unsafe extern "C" fn(Id, Sel) -> *const c_char = mem::transmute(objc_msgSend as *const c_void);
    let p = f(ns, sel("UTF8String"));
    if p.is_null() {
        String::new()
    } else {
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}

unsafe fn cfstr(s: &str) -> CFStringRef {
    let c = CString::new(s).unwrap_or_else(|_| CString::new("").unwrap());
    CFStringCreateWithCString(ptr::null(), c.as_ptr(), K_CF_STRING_ENCODING_UTF8)
}

unsafe fn from_cfstr(cf: CFTypeRef) -> Option<String> {
    if cf.is_null() || CFGetTypeID(cf) != CFStringGetTypeID() {
        return None;
    }
    let len = CFStringGetLength(cf);
    let cap = (len * 4 + 16) as usize;
    let mut buf = vec![0u8; cap];
    if CFStringGetCString(cf, buf.as_mut_ptr() as *mut c_char, cap as c_long, K_CF_STRING_ENCODING_UTF8) != 0 {
        let s = CStr::from_ptr(buf.as_ptr() as *const c_char).to_string_lossy().into_owned();
        Some(s)
    } else {
        None
    }
}

unsafe fn cfdict_str(dict: CFDictionaryRef, key: &str) -> String {
    let k = cfstr(key);
    let v = CFDictionaryGetValue(dict, k);
    CFRelease(k);
    from_cfstr(v).unwrap_or_default()
}

unsafe fn cfdict_i32(dict: CFDictionaryRef, key: &str) -> i32 {
    let k = cfstr(key);
    let v = CFDictionaryGetValue(dict, k);
    CFRelease(k);
    if v.is_null() || CFGetTypeID(v) != CFNumberGetTypeID() {
        return 0;
    }
    let mut out: i32 = 0;
    CFNumberGetValue(v, K_CF_NUMBER_SINT32_TYPE, &mut out as *mut i32 as *mut c_void);
    out
}

unsafe fn cfdict_f64(dict: CFDictionaryRef, key: &str) -> f64 {
    let k = cfstr(key);
    let v = CFDictionaryGetValue(dict, k);
    CFRelease(k);
    if v.is_null() || CFGetTypeID(v) != CFNumberGetTypeID() {
        return 0.0;
    }
    let mut out: f64 = 0.0;
    CFNumberGetValue(v, K_CF_NUMBER_FLOAT64_TYPE, &mut out as *mut f64 as *mut c_void);
    out
}

unsafe fn ax_attr(el: AXUIElementRef, attr: &str) -> Option<CFTypeRef> {
    let k = cfstr(attr);
    let mut val: CFTypeRef = ptr::null();
    let err = AXUIElementCopyAttributeValue(el, k, &mut val);
    CFRelease(k);
    if err == K_AX_ERROR_SUCCESS && !val.is_null() {
        Some(val)
    } else {
        None
    }
}

unsafe fn ax_str(el: AXUIElementRef, attr: &str) -> String {
    match ax_attr(el, attr) {
        Some(v) => {
            let s = from_cfstr(v).unwrap_or_default();
            CFRelease(v);
            s
        }
        None => String::new(),
    }
}

unsafe fn ax_bool(el: AXUIElementRef, attr: &str) -> Option<bool> {
    let v = ax_attr(el, attr)?;
    let res = if CFGetTypeID(v) == CFBooleanGetTypeID() {
        Some(CFBooleanGetValue(v) != 0)
    } else {
        None
    };
    CFRelease(v);
    res
}

unsafe fn ax_rect(el: AXUIElementRef) -> CGRect {
    let mut pt = CGPoint::default();
    let mut sz = CGSize::default();
    if let Some(pv) = ax_attr(el, "AXPosition") {
        if CFGetTypeID(pv) == AXValueGetTypeID() {
            AXValueGetValue(pv, K_AX_VALUE_CGPOINT_TYPE, &mut pt as *mut CGPoint as *mut c_void);
        }
        CFRelease(pv);
    }
    if let Some(sv) = ax_attr(el, "AXSize") {
        if CFGetTypeID(sv) == AXValueGetTypeID() {
            AXValueGetValue(sv, K_AX_VALUE_CGSIZE_TYPE, &mut sz as *mut CGSize as *mut c_void);
        }
        CFRelease(sv);
    }
    CGRect { origin: pt, size: sz }
}

unsafe fn ax_children(el: AXUIElementRef, attr: &str) -> Vec<AXUIElementRef> {
    let Some(arr) = ax_attr(el, attr) else {
        return Vec::new();
    };
    if CFGetTypeID(arr) != CFArrayGetTypeID() {
        CFRelease(arr);
        return Vec::new();
    }
    let n = CFArrayGetCount(arr);
    if n <= 0 {
        CFRelease(arr);
        return Vec::new();
    }
    let mut out = Vec::with_capacity(n as usize);
    for i in 0..n {
        let item = CFArrayGetValueAtIndex(arr, i);
        if !item.is_null() {
            CFRetain(item);
            out.push(item);
        }
    }
    CFRelease(arr);
    out
}

unsafe fn ax_press(el: AXUIElementRef) -> AXError {
    let act = cfstr("AXPress");
    let err = AXUIElementPerformAction(el, act);
    CFRelease(act);
    err
}

unsafe fn ax_raise(win: AXUIElementRef) {
    let act = cfstr("AXRaise");
    AXUIElementPerformAction(win, act);
    CFRelease(act);
}

// MARK: - JSON Formatting Helpers

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

// MARK: - Running Apps, Windows & Focus Management

#[derive(Clone)]
struct AppInfo {
    pid: i32,
    localized_name: String,
    bundle_id: String,
    bundle_path: String,
    policy: isize,
    obj: Id,
}

#[derive(Clone)]
struct WinInfo {
    owner: String,
    pid: i32,
    window_id: i32,
    title: String,
    layer: i32,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl WinInfo {
    fn to_json(&self) -> String {
        format!(
            "{{\"owner\":{},\"pid\":{},\"windowId\":{},\"title\":{},\"layer\":{},\"x\":{},\"y\":{},\"width\":{},\"height\":{}}}",
            json_escape(&self.owner),
            self.pid,
            self.window_id,
            json_escape(&self.title),
            self.layer,
            self.x,
            self.y,
            self.width,
            self.height
        )
    }
}

#[derive(Clone)]
struct AXItem {
    depth: usize,
    role: String,
    title: String,
    desc: String,
    value: String,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    mid_x: f64,
    mid_y: f64,
}

impl AXItem {
    fn to_json(&self) -> String {
        format!(
            "{{\"depth\":{},\"role\":{},\"title\":{},\"desc\":{},\"value\":{},\"x\":{},\"y\":{},\"width\":{},\"height\":{},\"midX\":{},\"midY\":{}}}",
            self.depth,
            json_escape(&self.role),
            json_escape(&self.title),
            json_escape(&self.desc),
            json_escape(&self.value),
            self.x,
            self.y,
            self.width,
            self.height,
            self.mid_x,
            self.mid_y
        )
    }
}

#[derive(Clone)]
struct OCRBox {
    text: String,
    confidence: f32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    mid_x: f64,
    mid_y: f64,
}

impl OCRBox {
    fn to_json(&self) -> String {
        format!(
            "{{\"text\":{},\"confidence\":{},\"x\":{},\"y\":{},\"width\":{},\"height\":{},\"midX\":{},\"midY\":{}}}",
            json_escape(&self.text),
            self.confidence,
            self.x,
            self.y,
            self.width,
            self.height,
            self.mid_x,
            self.mid_y
        )
    }
}

unsafe fn matching_apps(name: &str) -> Vec<AppInfo> {
    let needle = name.to_lowercase();
    let ws = msg_id(cls("NSWorkspace"), sel("sharedWorkspace"));
    let arr = msg_id(ws, sel("runningApplications"));
    let count = msg_usize(arr, sel("count"));
    let mut out = Vec::new();
    for i in 0..count {
        let a = msg_id_usize(arr, sel("objectAtIndex:"), i);
        if msg_bool(a, sel("isTerminated")) {
            continue;
        }
        let loc = from_nsstring(msg_id(a, sel("localizedName")));
        let bid = from_nsstring(msg_id(a, sel("bundleIdentifier")));
        if loc.to_lowercase().contains(&needle) || bid.to_lowercase().contains(&needle) {
            let pid = msg_i32(a, sel("processIdentifier"));
            let policy = msg_isize(a, sel("activationPolicy"));
            let burl = msg_id(a, sel("bundleURL"));
            let bpath = if !burl.is_null() {
                from_nsstring(msg_id(burl, sel("path")))
            } else {
                String::new()
            };
            CFRetain(a);
            out.push(AppInfo {
                pid,
                localized_name: loc,
                bundle_id: bid,
                bundle_path: bpath,
                policy,
                obj: a,
            });
        }
    }
    out
}

unsafe fn find_app(name: &str) -> Option<AppInfo> {
    let needle = name.to_lowercase();
    let apps = matching_apps(name);
    let pick = apps
        .iter()
        .find(|a| a.policy == 0 && a.localized_name.to_lowercase() == needle)
        .or_else(|| apps.iter().find(|a| a.policy == 0))
        .or_else(|| apps.iter().find(|a| a.localized_name.to_lowercase() == needle))
        .or_else(|| apps.first())
        .cloned();
    for a in apps {
        if pick.as_ref().map(|p| p.obj) != Some(a.obj) {
            CFRelease(a.obj);
        }
    }
    pick
}

unsafe fn current_frontmost_pid() -> i32 {
    let ws = msg_id(cls("NSWorkspace"), sel("sharedWorkspace"));
    let front = msg_id(ws, sel("frontmostApplication"));
    if front.is_null() {
        0
    } else {
        msg_i32(front, sel("processIdentifier"))
    }
}

unsafe fn app_bundle_path(app_obj: Id) -> String {
    if app_obj.is_null() {
        return String::new();
    }
    let url = msg_id(app_obj, sel("bundleURL"));
    if url.is_null() {
        return String::new();
    }
    from_nsstring(msg_id(url, sel("path")))
}

unsafe fn app_bundle_id(app_obj: Id) -> String {
    if app_obj.is_null() {
        return String::new();
    }
    from_nsstring(msg_id(app_obj, sel("bundleIdentifier")))
}

unsafe fn frontmost_app() -> Option<(i32, Id, AXUIElementRef)> {
    let ws = msg_id(cls("NSWorkspace"), sel("sharedWorkspace"));
    let front = msg_id(ws, sel("frontmostApplication"));
    if front.is_null() || msg_bool(front, sel("isTerminated")) {
        return None;
    }
    let pid = msg_i32(front, sel("processIdentifier"));
    CFRetain(front);
    let ax = AXUIElementCreateApplication(pid);
    let fw = ax_attr(ax, "AXFocusedWindow").unwrap_or(ptr::null());
    CFRelease(ax);
    Some((pid, front, fw))
}

unsafe fn pump_runloop(sec: f64) {
    let start = Instant::now();
    let rl = msg_id(cls("NSRunLoop"), sel("mainRunLoop"));
    let f_date: unsafe extern "C" fn(Id, Sel, f64) -> Id = mem::transmute(objc_msgSend as *const c_void);
    let dt = f_date(cls("NSDate"), sel("dateWithTimeIntervalSinceNow:"), sec);
    let f_run: unsafe extern "C" fn(Id, Sel, Id) = mem::transmute(objc_msgSend as *const c_void);
    f_run(rl, sel("runUntilDate:"), dt);
    if let Some(rem) = Duration::from_secs_f64(sec.max(0.0)).checked_sub(start.elapsed()) {
        if !rem.is_zero() {
            thread::sleep(rem);
        }
    }
}

unsafe fn list_visible_windows(app_filter: Option<&str>, on_screen_only: bool) -> Vec<WinInfo> {
    let opts = if on_screen_only {
        K_CG_WINDOW_LIST_OPTION_ON_SCREEN_ONLY | K_CG_WINDOW_LIST_EXCLUDE_DESKTOP_ELEMENTS
    } else {
        K_CG_WINDOW_LIST_EXCLUDE_DESKTOP_ELEMENTS
    };
    let list = CGWindowListCopyWindowInfo(opts, 0);
    if list.is_null() {
        return Vec::new();
    }
    let needle = app_filter.map(|s| s.to_lowercase());
    let matched_pids: HashSet<i32> = match app_filter {
        Some(f) => {
            let apps = matching_apps(f);
            let s: HashSet<i32> = apps.iter().map(|a| a.pid).collect();
            for a in apps {
                CFRelease(a.obj);
            }
            s
        }
        None => HashSet::new(),
    };

    let n = CFArrayGetCount(list);
    let mut out = Vec::new();
    for i in 0..n {
        let w = CFArrayGetValueAtIndex(list, i);
        let owner = cfdict_str(w, "kCGWindowOwnerName");
        let pid = cfdict_i32(w, "kCGWindowOwnerPID");
        if let Some(ref nd) = needle {
            if !owner.to_lowercase().contains(nd) && !matched_pids.contains(&pid) {
                continue;
            }
        }
        let title = cfdict_str(w, "kCGWindowName");
        let wid = cfdict_i32(w, "kCGWindowNumber");
        let layer = cfdict_i32(w, "kCGWindowLayer");
        let k_bounds = cfstr("kCGWindowBounds");
        let bounds = CFDictionaryGetValue(w, k_bounds);
        CFRelease(k_bounds);
        let (x, y, width, height) = if !bounds.is_null() {
            (
                cfdict_f64(bounds, "X"),
                cfdict_f64(bounds, "Y"),
                cfdict_f64(bounds, "Width"),
                cfdict_f64(bounds, "Height"),
            )
        } else {
            (0.0, 0.0, 0.0, 0.0)
        };
        out.push(WinInfo {
            owner,
            pid,
            window_id: wid,
            title,
            layer,
            x,
            y,
            width,
            height,
        });
    }
    CFRelease(list);
    out
}

unsafe fn visible_main_windows(app_filter: &str) -> Vec<WinInfo> {
    list_visible_windows(Some(app_filter), true)
        .into_iter()
        .filter(|w| w.layer == 0 && w.width >= 100.0 && w.height >= 100.0)
        .collect()
}

fn is_browser_app(app: Option<&AppInfo>, app_name: &str) -> bool {
    let bid = app.map(|a| a.bundle_id.to_lowercase()).unwrap_or_default();
    let browser_bids = [
        "com.google.chrome",
        "org.chromium.chromium",
        "com.apple.safari",
        "org.mozilla.firefox",
        "company.thebrowser.browser",
        "com.microsoft.edgemac",
        "com.brave.browser",
        "com.alex313031.thorium",
    ];
    if browser_bids.iter().any(|b| bid.starts_with(b)) {
        return true;
    }
    let hay = format!(
        "{} {}",
        app_name.to_lowercase(),
        app.map(|a| a.localized_name.to_lowercase()).unwrap_or_default()
    );
    let tokens = ["chromium", "chrome", "thorium", "safari", "firefox", "microsoft edge", "brave browser"];
    if tokens.iter().any(|t| hay.contains(t)) {
        return true;
    }
    hay.split_whitespace().any(|w| w == "arc")
}

fn default_min_y(explicit: Option<&str>, app: Option<&AppInfo>, app_name: &str, scope: &str, win_y: Option<f64>) -> f64 {
    if let Some(v) = explicit.and_then(|s| s.parse::<f64>().ok()) {
        return v;
    }
    if scope == "window" && is_browser_app(app, app_name) {
        return (win_y.unwrap_or(0.0) + 70.0).max(95.0);
    }
    0.0
}

unsafe fn hit_test_top_pid(x: f64, y: f64) -> Option<i32> {
    let pt = CGPoint { x, y };
    let list = CGWindowListCopyWindowInfo(K_CG_WINDOW_LIST_OPTION_ON_SCREEN_ONLY | K_CG_WINDOW_LIST_EXCLUDE_DESKTOP_ELEMENTS, 0);
    if list.is_null() {
        return None;
    }
    let n = CFArrayGetCount(list);
    let mut hit = None;
    for i in 0..n {
        let w = CFArrayGetValueAtIndex(list, i);
        if cfdict_i32(w, "kCGWindowLayer") != 0 {
            continue;
        }
        let kb = cfstr("kCGWindowBounds");
        let bounds = CFDictionaryGetValue(w, kb);
        CFRelease(kb);
        if bounds.is_null() {
            continue;
        }
        let r = CGRect {
            origin: CGPoint {
                x: cfdict_f64(bounds, "X"),
                y: cfdict_f64(bounds, "Y"),
            },
            size: CGSize {
                width: cfdict_f64(bounds, "Width"),
                height: cfdict_f64(bounds, "Height"),
            },
        };
        if r.size.width >= 5.0 && r.size.height >= 5.0 && r.contains(pt) {
            hit = Some(cfdict_i32(w, "kCGWindowOwnerPID"));
            break;
        }
    }
    CFRelease(list);
    hit
}

// MARK: - Focus Session Guard (flock + idle check + signal-safe restore)

const K_CG_EVENT_LEFT_MOUSE_DRAGGED: u32 = 6;
const K_CG_EVENT_RIGHT_MOUSE_DRAGGED: u32 = 7;

const FOCUS_LOCK_PATH: &str = "/tmp/macaxctl.focus.lock";
const RESTORE_STATE_PATH: &str = "/tmp/macaxctl.restore.json";
const RESTORE_STATE_CSTR: &[u8] = b"/tmp/macaxctl.restore.json\0";
const LAST_SELF_HID_PATH: &str = "/tmp/macaxctl.self_hid";

static LOCK_FD: AtomicI32 = AtomicI32::new(-1);
static SAVED_PID: AtomicI32 = AtomicI32::new(0);
static SHOULD_RESTORE: AtomicBool = AtomicBool::new(false);
static SAVED_MOUSE_VALID: AtomicBool = AtomicBool::new(false);
static mut SAVED_MOUSE_X: f64 = 0.0;
static mut SAVED_MOUSE_Y: f64 = 0.0;
static mut SAVED_APP_OBJ: Id = ptr::null_mut();
static mut SAVED_WIN_AX: AXUIElementRef = ptr::null();

struct FocusGuard {
    active: bool,
}

impl FocusGuard {
    fn new() -> Self {
        Self { active: true }
    }
    unsafe fn finish(mut self) -> bool {
        self.active = false;
        finish_focus_steal()
    }
}

impl Drop for FocusGuard {
    fn drop(&mut self) {
        if self.active {
            self.active = false;
            unsafe {
                let _ = finish_focus_steal();
            }
        }
    }
}

// Strict async-signal-safe handler only: never call malloc/ObjC/CF/CG inside signal context.
// If SHOULD_RESTORE is still armed, preserve RESTORE_STATE_PATH so the next invocation heals cleanly.
extern "C" fn signal_restore_handler(sig: c_int) {
    unsafe {
        if !SHOULD_RESTORE.load(Ordering::Acquire) {
            unlink(RESTORE_STATE_CSTR.as_ptr() as *const c_char);
        }
        let fd = LOCK_FD.swap(-1, Ordering::SeqCst);
        if fd >= 0 {
            flock(fd, LOCK_UN);
            close(fd);
        }
        _exit(128 + sig);
    }
}

unsafe fn acquire_focus_lock(timeout_sec: f64) -> bool {
    if LOCK_FD.load(Ordering::SeqCst) >= 0 {
        return true;
    }
    let cpath = CString::new(FOCUS_LOCK_PATH).unwrap();
    let fd = open(cpath.as_ptr(), O_CREAT | O_RDWR, 0o600);
    if fd < 0 {
        return false;
    }
    let deadline = Instant::now() + Duration::from_secs_f64(timeout_sec.max(0.0));
    loop {
        if flock(fd, LOCK_EX | LOCK_NB) == 0 {
            LOCK_FD.store(fd, Ordering::SeqCst);
            signal(SIGINT, signal_restore_handler);
            signal(SIGTERM, signal_restore_handler);
            signal(SIGHUP, signal_restore_handler);
            heal_stale_restore();
            return true;
        }
        if Instant::now() >= deadline {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    close(fd);
    false
}

unsafe fn release_focus_lock() {
    let fd = LOCK_FD.swap(-1, Ordering::SeqCst);
    if fd >= 0 {
        flock(fd, LOCK_UN);
        close(fd);
    }
}

unsafe fn heal_stale_restore() {
    let Ok(txt) = fs::read_to_string(RESTORE_STATE_PATH) else {
        return;
    };
    let _ = fs::remove_file(RESTORE_STATE_PATH);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
    let mut pid: i32 = 0;
    let mut mx: f64 = f64::NAN;
    let mut my: f64 = f64::NAN;
    let mut ts: f64 = 0.0;
    for part in txt.trim_matches(|c| c == '{' || c == '}').split(',') {
        let mut kv = part.splitn(2, ':');
        let k = kv.next().unwrap_or("").trim().trim_matches('"');
        let v = kv.next().unwrap_or("").trim();
        match k {
            "pid" => pid = v.parse().unwrap_or(0),
            "mouseX" => mx = v.parse().unwrap_or(f64::NAN),
            "mouseY" => my = v.parse().unwrap_or(f64::NAN),
            "createdAt" => ts = v.parse().unwrap_or(0.0),
            _ => {}
        }
    }
    let age = now - ts;
    if pid > 0 && age >= 0.0 && age < 30.0 {
        if mx.is_finite() && my.is_finite() && (-16384.0..=32768.0).contains(&mx) && (-16384.0..=32768.0).contains(&my) {
            CGWarpMouseCursorPosition(CGPoint { x: mx, y: my });
            CGAssociateMouseAndMouseCursorPosition(1);
        }
        let f_pid: unsafe extern "C" fn(Id, Sel, i32) -> Id = mem::transmute(objc_msgSend as *const c_void);
        let app = f_pid(cls("NSRunningApplication"), sel("runningApplicationWithProcessIdentifier:"), pid);
        if !app.is_null() && !msg_bool(app, sel("isTerminated")) {
            let f_act: unsafe extern "C" fn(Id, Sel, usize) -> u8 = mem::transmute(objc_msgSend as *const c_void);
            f_act(app, sel("activateWithOptions:"), 2);
        }
    }
}

unsafe fn check_user_idle(min_idle_sec: f64) -> bool {
    let flags = CGEventSourceFlagsState(K_CG_EVENT_SOURCE_STATE_COMBINED_SESSION);
    let mods = K_CG_EVENT_FLAG_MASK_COMMAND
        | K_CG_EVENT_FLAG_MASK_SHIFT
        | K_CG_EVENT_FLAG_MASK_ALTERNATE
        | K_CG_EVENT_FLAG_MASK_CONTROL;
    if (flags & mods) != 0 {
        return false;
    }
    let key_since = CGEventSourceSecondsSinceLastEventType(K_CG_EVENT_SOURCE_STATE_COMBINED_SESSION, K_CG_EVENT_KEY_DOWN);
    if key_since < min_idle_sec {
        return false;
    }
    let ptr_evs = [
        K_CG_EVENT_MOUSE_MOVED,
        K_CG_EVENT_LEFT_MOUSE_DOWN,
        K_CG_EVENT_RIGHT_MOUSE_DOWN,
        K_CG_EVENT_LEFT_MOUSE_DRAGGED,
        K_CG_EVENT_RIGHT_MOUSE_DRAGGED,
        K_CG_EVENT_SCROLL_WHEEL,
    ];
    let min_ptr = ptr_evs
        .iter()
        .map(|&e| CGEventSourceSecondsSinceLastEventType(K_CG_EVENT_SOURCE_STATE_COMBINED_SESSION, e))
        .fold(999.0_f64, f64::min);
    if min_ptr < min_idle_sec {
        // 僅當本工具剛實際執行過游標歸還（< 1.5s）且只有純 MOUSE_MOVED（非點擊/拖曳/滾輪）未移開 4px 時才豁免
        let click_or_scroll = [
            K_CG_EVENT_LEFT_MOUSE_DOWN,
            K_CG_EVENT_RIGHT_MOUSE_DOWN,
            K_CG_EVENT_LEFT_MOUSE_DRAGGED,
            K_CG_EVENT_RIGHT_MOUSE_DRAGGED,
            K_CG_EVENT_SCROLL_WHEEL,
        ]
        .iter()
        .map(|&e| CGEventSourceSecondsSinceLastEventType(K_CG_EVENT_SOURCE_STATE_COMBINED_SESSION, e))
        .fold(999.0_f64, f64::min);
        if click_or_scroll < min_idle_sec {
            return false;
        }
        if let Ok(txt) = fs::read_to_string(LAST_SELF_HID_PATH) {
            let parts: Vec<&str> = txt.trim().split(',').collect();
            if parts.len() == 3 {
                let ts: f64 = parts[0].parse().unwrap_or(0.0);
                let sx: f64 = parts[1].parse().unwrap_or(0.0);
                let sy: f64 = parts[2].parse().unwrap_or(0.0);
                let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
                if (now - ts) >= 0.0 && (now - ts) < 1.5 {
                    let ev = CGEventCreate(ptr::null_mut());
                    if !ev.is_null() {
                        let loc = CGEventGetLocation(ev);
                        CFRelease(ev);
                        if (loc.x - sx).hypot(loc.y - sy) <= 4.0 {
                            return true;
                        }
                    }
                }
            }
        }
        return false;
    }
    true
}

unsafe fn begin_focus_steal(restore_on_end: bool) {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    if !SAVED_APP_OBJ.is_null() {
        CFRelease(SAVED_APP_OBJ);
        SAVED_APP_OBJ = ptr::null_mut();
    }
    if !SAVED_WIN_AX.is_null() {
        CFRelease(SAVED_WIN_AX);
        SAVED_WIN_AX = ptr::null();
    }
    SAVED_PID.store(0, Ordering::SeqCst);
    SAVED_MOUSE_VALID.store(false, Ordering::SeqCst);

    let ev = CGEventCreate(ptr::null_mut());
    if !ev.is_null() {
        let loc = CGEventGetLocation(ev);
        SAVED_MOUSE_X = loc.x;
        SAVED_MOUSE_Y = loc.y;
        SAVED_MOUSE_VALID.store(loc.x.is_finite() && loc.y.is_finite(), Ordering::SeqCst);
        CFRelease(ev);
    }
    if let Some((pid, app, fw)) = frontmost_app() {
        SAVED_PID.store(pid, Ordering::SeqCst);
        SAVED_APP_OBJ = app;
        SAVED_WIN_AX = fw;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        let (mx, my) = (ptr::addr_of!(SAVED_MOUSE_X).read(), ptr::addr_of!(SAVED_MOUSE_Y).read());
        let json = format!(
            "{{\"pid\":{},\"mouseX\":{},\"mouseY\":{},\"createdAt\":{}}}",
            pid, mx, my, now
        );
        if let Ok(mut f) = fs::OpenOptions::new().create(true).write(true).truncate(true).mode(0o600).open(RESTORE_STATE_PATH) {
            let _ = f.write_all(json.as_bytes());
        }
    }
    SHOULD_RESTORE.store(restore_on_end, Ordering::Release);
}

unsafe fn finish_focus_steal() -> bool {
    let mut restored = false;
    let should_restore = SHOULD_RESTORE.swap(false, Ordering::AcqRel);
    let mouse_valid = SAVED_MOUSE_VALID.swap(false, Ordering::SeqCst);
    let saved_pid = SAVED_PID.load(Ordering::SeqCst);
    let (mx, my) = (ptr::addr_of!(SAVED_MOUSE_X).read(), ptr::addr_of!(SAVED_MOUSE_Y).read());
    if should_restore {
        thread::sleep(Duration::from_millis(80));
        if mouse_valid {
            CGWarpMouseCursorPosition(CGPoint { x: mx, y: my });
            CGAssociateMouseAndMouseCursorPosition(1);
        }
        if saved_pid > 0 && !SAVED_APP_OBJ.is_null() && !msg_bool(SAVED_APP_OBJ, sel("isTerminated")) {
            let ax_saved = AXUIElementCreateApplication(saved_pid);
            if !ax_saved.is_null() {
                let k_front = cfstr("AXFrontmost");
                AXUIElementSetAttributeValue(ax_saved, k_front, kCFBooleanTrue);
                CFRelease(k_front);
            }

            let f_act: unsafe extern "C" fn(Id, Sel, usize) -> u8 = mem::transmute(objc_msgSend as *const c_void);
            f_act(SAVED_APP_OBJ, sel("activateWithOptions:"), 2);
            if !SAVED_WIN_AX.is_null() {
                let km = cfstr("AXMain");
                AXUIElementSetAttributeValue(SAVED_WIN_AX, km, kCFBooleanTrue);
                CFRelease(km);
                ax_raise(SAVED_WIN_AX);
            }

            let wait1 = Instant::now() + Duration::from_millis(500);
            while Instant::now() < wait1 {
                if current_frontmost_pid() == saved_pid {
                    restored = true;
                    break;
                }
                pump_runloop(0.04);
            }

            if !restored {
                let bpath = app_bundle_path(SAVED_APP_OBJ);
                let bid = app_bundle_id(SAVED_APP_OBJ);
                if !bpath.is_empty() {
                    let _ = Command::new("/usr/bin/open").arg("-a").arg(&bpath).status();
                } else if !bid.is_empty() {
                    let _ = Command::new("/usr/bin/open").arg("-b").arg(&bid).status();
                }
                f_act(SAVED_APP_OBJ, sel("activateWithOptions:"), 2);
                let wait2 = Instant::now() + Duration::from_millis(1000);
                while Instant::now() < wait2 {
                    if current_frontmost_pid() == saved_pid {
                        restored = true;
                        break;
                    }
                    pump_runloop(0.04);
                }
            }

            if restored {
                if !SAVED_WIN_AX.is_null() {
                    let km = cfstr("AXMain");
                    AXUIElementSetAttributeValue(SAVED_WIN_AX, km, kCFBooleanTrue);
                    CFRelease(km);
                    ax_raise(SAVED_WIN_AX);
                }
                pump_runloop(0.05);
            } else {
                eprintln!(
                    "WARNING: 焦點未能確實歸還至原前景 App (expectedPid={}, actualPid={})",
                    saved_pid,
                    current_frontmost_pid()
                );
            }
            if !ax_saved.is_null() {
                CFRelease(ax_saved);
            }
        }
        if mouse_valid {
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
            let line = format!("{:.3},{:.1},{:.1}", now, mx, my);
            if let Ok(mut f) = fs::OpenOptions::new().create(true).write(true).truncate(true).mode(0o600).open(LAST_SELF_HID_PATH) {
                let _ = f.write_all(line.as_bytes());
            }
        }
    }
    if !SAVED_APP_OBJ.is_null() {
        CFRelease(SAVED_APP_OBJ);
        SAVED_APP_OBJ = ptr::null_mut();
    }
    if !SAVED_WIN_AX.is_null() {
        CFRelease(SAVED_WIN_AX);
        SAVED_WIN_AX = ptr::null();
    }
    SAVED_PID.store(0, Ordering::SeqCst);
    let _ = fs::remove_file(RESTORE_STATE_PATH);
    release_focus_lock();
    restored
}

unsafe fn activate_target_window(app: &AppInfo, ax_app: AXUIElementRef, require_front: bool) -> bool {
    let on_space = list_visible_windows(None, true).iter().any(|w| w.pid == app.pid && w.layer == 0);
    let f_act: unsafe extern "C" fn(Id, Sel, usize) -> u8 = mem::transmute(objc_msgSend as *const c_void);
    f_act(app.obj, sel("activateWithOptions:"), 2);
    let wins = ax_children(ax_app, "AXWindows");
    if let Some(&w) = wins.first() {
        let km = cfstr("AXMain");
        AXUIElementSetAttributeValue(w, km, kCFBooleanTrue);
        CFRelease(km);
        ax_raise(w);
    }
    for w in wins {
        CFRelease(w);
    }

    let wait1 = Instant::now() + Duration::from_secs_f64(if on_space { 0.5 } else { 0.2 });
    while Instant::now() < wait1 {
        if current_frontmost_pid() == app.pid {
            return true;
        }
        pump_runloop(0.04);
    }

    if !app.bundle_path.is_empty() || !app.bundle_id.is_empty() {
        if !app.bundle_path.is_empty() {
            let _ = Command::new("/usr/bin/open").arg("-a").arg(&app.bundle_path).status();
        } else {
            let _ = Command::new("/usr/bin/open").arg("-b").arg(&app.bundle_id).status();
        }
        f_act(app.obj, sel("activateWithOptions:"), 2);
        let wins2 = ax_children(ax_app, "AXWindows");
        if let Some(&w) = wins2.first() {
            ax_raise(w);
        }
        for w in wins2 {
            CFRelease(w);
        }
        let wait2 = Instant::now() + Duration::from_secs_f64(1.2);
        while Instant::now() < wait2 {
            if current_frontmost_pid() == app.pid {
                pump_runloop(0.08);
                return true;
            }
            pump_runloop(0.05);
        }
    }

    let ok = current_frontmost_pid() == app.pid;
    if require_front && !ok {
        eprintln!("ERROR: 目標 App '{}' 未取得前景焦點，拒絕送出 CGEvent", app.localized_name);
    }
    ok
}

unsafe fn prepare_focus_steal(app: &AppInfo, ax_app: AXUIElementRef, require_front: bool) -> Option<ExitCode> {
    if !acquire_focus_lock(5.0) {
        eprintln!("ERROR: 等待焦點互斥鎖逾時");
        return Some(ExitCode::LockTimeout);
    }
    if !check_user_idle(0.8) {
        release_focus_lock();
        eprintln!("ERROR: 偵測到使用者正在輸入或操作滑鼠，主動避讓不搶焦點");
        return Some(ExitCode::UserActive);
    }
    begin_focus_steal(true);
    let ok = activate_target_window(app, ax_app, require_front);
    if require_front && !ok {
        let _ = finish_focus_steal();
        return Some(ExitCode::FocusFailed);
    }
    None
}

// MARK: - AX Traversal & Snapshot Verification

unsafe fn enable_web_accessibility(ax_app: AXUIElementRef) {
    if !ax_app.is_null() {
        let _ = AXUIElementSetMessagingTimeout(ax_app, 1.5);
    }
    for attr in ["AXEnhancedUserInterface", "AXManualAccessibility"] {
        let k = cfstr(attr);
        AXUIElementSetAttributeValue(ax_app, k, kCFBooleanTrue);
        CFRelease(k);
    }
}

unsafe fn collect_roots(ax_app: AXUIElementRef, scope: &str) -> Vec<AXUIElementRef> {
    let mut roots: Vec<AXUIElementRef> = Vec::new();
    let push_uniq = |el: AXUIElementRef, vec: &mut Vec<AXUIElementRef>| {
        if el.is_null() {
            return;
        }
        if vec.iter().any(|&x| CFEqual(x, el) != 0) {
            CFRelease(el);
        } else {
            vec.push(el);
        }
    };

    match scope {
        "menubar" => {
            if let Some(mb) = ax_attr(ax_app, "AXMenuBar") {
                push_uniq(mb, &mut roots);
            }
        }
        "all" => {
            if let Some(fw) = ax_attr(ax_app, "AXFocusedWindow") {
                push_uniq(fw, &mut roots);
            }
            for w in ax_children(ax_app, "AXWindows") {
                push_uniq(w, &mut roots);
            }
            if let Some(mb) = ax_attr(ax_app, "AXMenuBar") {
                push_uniq(mb, &mut roots);
            }
            if roots.is_empty() {
                CFRetain(ax_app);
                roots.push(ax_app);
            }
        }
        _ => {
            let wins = ax_children(ax_app, "AXWindows");
            if let Some(&first) = wins.first() {
                CFRetain(first);
                roots.push(first);
            } else {
                CFRetain(ax_app);
                roots.push(ax_app);
            }
            for w in wins {
                CFRelease(w);
            }
        }
    }
    roots
}

const MAX_AX_NODES: usize = 5000;

unsafe fn walk_ax_inner(
    el: AXUIElementRef,
    depth: usize,
    max_depth: usize,
    roles: Option<&HashSet<String>>,
    query_lower: Option<&str>,
    min_y: f64,
    require_rect: bool,
    visited: &mut usize,
    out: &mut Vec<(AXUIElementRef, AXItem)>,
) {
    if depth > max_depth || *visited >= MAX_AX_NODES {
        return;
    }
    *visited += 1;
    let role = ax_str(el, "AXRole");
    let title = ax_str(el, "AXTitle");
    let desc = ax_str(el, "AXDescription");
    let val = ax_str(el, "AXValue");
    let combined = format!("{} {} {}", title, desc, val).trim().to_string();

    let role_ok = roles.map(|rs| rs.contains(&role)).unwrap_or(true);
    if role_ok && !combined.is_empty() {
        let r = ax_rect(el);
        let has_geom = r.size.width > 0.0 && r.size.height > 0.0;
        let pass_geom = !require_rect || (r.origin.y >= min_y && has_geom);
        if pass_geom {
            let match_q = query_lower
                .map(|ql| combined.to_lowercase().contains(ql))
                .unwrap_or(true);
            if match_q {
                CFRetain(el);
                let val_trunc: String = val.chars().take(240).collect();
                out.push((
                    el,
                    AXItem {
                        depth,
                        role,
                        title,
                        desc,
                        value: val_trunc,
                        x: r.origin.x as i32,
                        y: r.origin.y as i32,
                        width: r.size.width as i32,
                        height: r.size.height as i32,
                        mid_x: r.mid_x(),
                        mid_y: r.mid_y(),
                    },
                ));
            }
        }
    }

    for child in ax_children(el, "AXChildren") {
        if *visited < MAX_AX_NODES {
            walk_ax_inner(child, depth + 1, max_depth, roles, query_lower, min_y, require_rect, visited, out);
        }
        CFRelease(child);
    }
}

unsafe fn walk_ax(
    el: AXUIElementRef,
    depth: usize,
    max_depth: usize,
    roles: Option<&HashSet<String>>,
    query: Option<&str>,
    min_y: f64,
    require_rect: bool,
    out: &mut Vec<(AXUIElementRef, AXItem)>,
) {
    let ql = query.map(|q| q.to_lowercase());
    let mut visited = 0usize;
    walk_ax_inner(el, depth, max_depth, roles, ql.as_deref(), min_y, require_rect, &mut visited, out);
}

fn free_ax_matches(matches: Vec<(AXUIElementRef, AXItem)>) {
    unsafe {
        for (el, _) in matches {
            CFRelease(el);
        }
    }
}

#[derive(PartialEq, Eq)]
struct UIStateSignature {
    win_title: String,
    elem_value: String,
    elem_enabled: Option<bool>,
    elem_focused: Option<bool>,
    item_count: usize,
    digest: u64,
}

unsafe fn capture_signature(ax_app: AXUIElementRef, scope: &str, element: AXUIElementRef) -> UIStateSignature {
    let wins = ax_children(ax_app, "AXWindows");
    let win_title = wins.first().map(|&w| ax_str(w, "AXTitle")).unwrap_or_default();
    for w in wins {
        CFRelease(w);
    }
    let elem_value = if !element.is_null() { ax_str(element, "AXValue") } else { String::new() };
    let elem_enabled = if !element.is_null() { ax_bool(element, "AXEnabled") } else { None };
    let elem_focused = if !element.is_null() { ax_bool(element, "AXFocused") } else { None };

    let watch_roles: HashSet<String> = ["AXButton", "AXLink", "AXStaticText", "AXTextField", "AXTextArea", "AXSheet"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let mut found = Vec::new();
    let roots = collect_roots(ax_app, scope);
    for &r in &roots {
        walk_ax(r, 0, 24, Some(&watch_roles), None, 0.0, false, &mut found);
        CFRelease(r);
    }
    let item_count = found.len();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for (_, it) in found.iter().take(80) {
        it.role.hash(&mut hasher);
        it.title.hash(&mut hasher);
        it.value.hash(&mut hasher);
    }
    let digest = hasher.finish();
    free_ax_matches(found);

    UIStateSignature {
        win_title,
        elem_value,
        elem_enabled,
        elem_focused,
        item_count,
        digest,
    }
}

fn match_field(it: &AXItem, target: &str, contains: bool) -> bool {
    let fields = [&it.title, &it.desc, &it.value];
    if contains {
        let lower = target.to_lowercase();
        fields.iter().any(|f| f.to_lowercase().contains(&lower))
    } else {
        fields.iter().any(|f| *f == target)
    }
}

unsafe fn element_still_present(
    ax_app: AXUIElementRef,
    scope: &str,
    roles: &HashSet<String>,
    target: &str,
    contains: bool,
    min_y: f64,
    require_rect: bool,
) -> bool {
    let mut found = Vec::new();
    let roots = collect_roots(ax_app, scope);
    for &r in &roots {
        walk_ax(r, 0, 38, Some(roles), None, min_y, require_rect, &mut found);
        CFRelease(r);
    }
    let hit = found.iter().any(|(_, it)| match_field(it, target, contains));
    free_ax_matches(found);
    hit
}

unsafe fn wait_for_state_change(
    before: &UIStateSignature,
    ax_app: AXUIElementRef,
    scope: &str,
    element: AXUIElementRef,
    roles: &HashSet<String>,
    target: &str,
    contains: bool,
    min_y: f64,
    require_rect: bool,
    expect_appear: Option<&str>,
    expect_disappear: Option<&str>,
    timeout_sec: f64,
) -> (bool, bool) {
    let has_explicit = expect_appear.is_some() || expect_disappear.is_some();
    let deadline = Instant::now() + Duration::from_secs_f64(timeout_sec);
    while Instant::now() < deadline {
        thread::sleep(Duration::from_millis(80));
        if has_explicit {
            let mut appear_ok = true;
            let mut disappear_ok = true;
            if let Some(app_txt) = expect_appear {
                let mut tmp = Vec::new();
                let roots = collect_roots(ax_app, scope);
                for &r in &roots {
                    walk_ax(r, 0, 38, None, Some(app_txt), 0.0, false, &mut tmp);
                    CFRelease(r);
                }
                appear_ok = !tmp.is_empty();
                free_ax_matches(tmp);
            }
            if let Some(dis_txt) = expect_disappear {
                let mut tmp = Vec::new();
                let roots = collect_roots(ax_app, scope);
                for &r in &roots {
                    walk_ax(r, 0, 38, None, Some(dis_txt), 0.0, false, &mut tmp);
                    CFRelease(r);
                }
                disappear_ok = tmp.is_empty();
                free_ax_matches(tmp);
            }
            if appear_ok && disappear_ok {
                return (true, expect_disappear.is_some());
            }
            continue;
        }
        if !element_still_present(ax_app, scope, roles, target, contains, min_y, require_rect) {
            return (true, true);
        }
        let now_sig = capture_signature(ax_app, scope, element);
        if &now_sig != before {
            return (true, false);
        }
    }
    (false, false)
}

// MARK: - Low-Level CGEvent + Pasteboard

unsafe fn click_point(x: f64, y: f64) {
    let pt = CGPoint { x, y };
    let src = CGEventSourceCreate(K_CG_EVENT_SOURCE_STATE_PRIVATE);
    if !src.is_null() {
        CGEventSourceSetLocalEventsSuppressionInterval(src, 0.0);
    }
    let mv = CGEventCreateMouseEvent(src, K_CG_EVENT_MOUSE_MOVED, pt, K_CG_MOUSE_BUTTON_LEFT);
    let dn = CGEventCreateMouseEvent(src, K_CG_EVENT_LEFT_MOUSE_DOWN, pt, K_CG_MOUSE_BUTTON_LEFT);
    let up = CGEventCreateMouseEvent(src, K_CG_EVENT_LEFT_MOUSE_UP, pt, K_CG_MOUSE_BUTTON_LEFT);
    if !mv.is_null() { CGEventPost(K_CG_HID_EVENT_TAP, mv); CFRelease(mv); }
    thread::sleep(Duration::from_millis(25));
    if !dn.is_null() { CGEventPost(K_CG_HID_EVENT_TAP, dn); CFRelease(dn); }
    thread::sleep(Duration::from_millis(25));
    if !up.is_null() { CGEventPost(K_CG_HID_EVENT_TAP, up); CFRelease(up); }
    if !src.is_null() { CFRelease(src); }
}

unsafe fn post_mouse_to_pid(pid: i32, x: f64, y: f64) -> bool {
    let pt = CGPoint { x, y };
    let src = CGEventSourceCreate(K_CG_EVENT_SOURCE_STATE_PRIVATE);
    if !src.is_null() {
        CGEventSourceSetLocalEventsSuppressionInterval(src, 0.0);
    }
    let dn = CGEventCreateMouseEvent(src, K_CG_EVENT_LEFT_MOUSE_DOWN, pt, K_CG_MOUSE_BUTTON_LEFT);
    let up = CGEventCreateMouseEvent(src, K_CG_EVENT_LEFT_MOUSE_UP, pt, K_CG_MOUSE_BUTTON_LEFT);
    let ok = !dn.is_null() && !up.is_null();
    if ok {
        CGEventPostToPid(pid, dn);
        thread::sleep(Duration::from_millis(25));
        CGEventPostToPid(pid, up);
    }
    if !dn.is_null() { CFRelease(dn); }
    if !up.is_null() { CFRelease(up); }
    if !src.is_null() { CFRelease(src); }
    ok
}

unsafe fn post_scroll(to_pid: Option<i32>, x: f64, y: f64, dy: i32, dx: i32, repeat: usize) -> bool {
    let pt = CGPoint { x, y };
    let src = CGEventSourceCreate(K_CG_EVENT_SOURCE_STATE_PRIVATE);
    if !src.is_null() {
        CGEventSourceSetLocalEventsSuppressionInterval(src, 0.0);
    }
    if to_pid.is_none() {
        CGWarpMouseCursorPosition(pt);
        CGAssociateMouseAndMouseCursorPosition(1);
        thread::sleep(Duration::from_millis(20));
    }
    let mut ok = false;
    for i in 0..repeat.max(1) {
        let ev = CGEventCreateScrollWheelEvent2(src, K_CG_SCROLL_EVENT_UNIT_LINE, 2, dy, dx, 0);
        if !ev.is_null() {
            CGEventSetLocation(ev, pt);
            if let Some(pid) = to_pid {
                CGEventPostToPid(pid, ev);
            } else {
                CGEventPost(K_CG_HID_EVENT_TAP, ev);
            }
            CFRelease(ev);
            ok = true;
        }
        if i + 1 < repeat.max(1) {
            thread::sleep(Duration::from_millis(45));
        }
    }
    if !src.is_null() { CFRelease(src); }
    ok
}

fn key_code(name: &str) -> Option<u16> {
    match name.to_lowercase().as_str() {
        "a" => Some(0), "s" => Some(1), "d" => Some(2), "f" => Some(3), "h" => Some(4),
        "g" => Some(5), "z" => Some(6), "x" => Some(7), "c" => Some(8), "v" => Some(9),
        "b" => Some(11), "q" => Some(12), "w" => Some(13), "e" => Some(14), "r" => Some(15),
        "y" => Some(16), "t" => Some(17),
        "1" => Some(18), "2" => Some(19), "3" => Some(20), "4" => Some(21), "6" => Some(22),
        "5" => Some(23), "equal" | "=" => Some(24), "9" => Some(25), "7" => Some(26),
        "minus" | "-" => Some(27), "8" => Some(28), "0" => Some(29),
        "o" => Some(31), "u" => Some(32), "i" => Some(34), "p" => Some(35),
        "enter" | "return" => Some(36), "l" => Some(37), "j" => Some(38), "k" => Some(40),
        "comma" | "," => Some(43), "slash" | "/" => Some(44), "n" => Some(45), "m" => Some(46),
        "period" | "." => Some(47), "tab" => Some(48), "space" => Some(49),
        "backspace" | "delete" => Some(51), "esc" | "escape" => Some(53),
        "home" => Some(115), "pageup" | "page_up" => Some(116),
        "end" => Some(119), "pagedown" | "page_down" => Some(121),
        "left" => Some(123), "right" => Some(124), "down" => Some(125), "up" => Some(126),
        _ => None,
    }
}

unsafe fn send_key(code: u16, flags: u64, to_pid: Option<i32>) {
    let src = CGEventSourceCreate(K_CG_EVENT_SOURCE_STATE_PRIVATE);
    if !src.is_null() {
        CGEventSourceSetLocalEventsSuppressionInterval(src, 0.0);
    }
    let kd = CGEventCreateKeyboardEvent(src, code, true);
    let ku = CGEventCreateKeyboardEvent(src, code, false);
    if !kd.is_null() { CGEventSetFlags(kd, flags); }
    if !ku.is_null() { CGEventSetFlags(ku, flags); }
    if let Some(pid) = to_pid {
        if !kd.is_null() { CGEventPostToPid(pid, kd); }
        thread::sleep(Duration::from_millis(30));
        if !ku.is_null() { CGEventPostToPid(pid, ku); }
    } else {
        if !kd.is_null() { CGEventPost(K_CG_HID_EVENT_TAP, kd); }
        thread::sleep(Duration::from_millis(30));
        if !ku.is_null() { CGEventPost(K_CG_HID_EVENT_TAP, ku); }
    }
    if !kd.is_null() { CFRelease(kd); }
    if !ku.is_null() { CFRelease(ku); }
    if !src.is_null() { CFRelease(src); }
}

unsafe fn backup_pasteboard() -> Vec<Vec<(Id, Id)>> {
    let pb = msg_id(cls("NSPasteboard"), sel("generalPasteboard"));
    let items = msg_id(pb, sel("pasteboardItems"));
    let count = msg_usize(items, sel("count"));
    let mut saved = Vec::new();
    for i in 0..count {
        let item = msg_id_usize(items, sel("objectAtIndex:"), i);
        let types = msg_id(item, sel("types"));
        let tc = msg_usize(types, sel("count"));
        let mut pairs = Vec::new();
        for j in 0..tc {
            let t = msg_id_usize(types, sel("objectAtIndex:"), j);
            let d = msg_id_id(item, sel("dataForType:"), t);
            if !d.is_null() {
                CFRetain(t);
                CFRetain(d);
                pairs.push((t, d));
            }
        }
        if !pairs.is_empty() {
            saved.push(pairs);
        }
    }
    saved
}

unsafe fn write_pasteboard_text(text: &str, concealed: bool) -> isize {
    let pb = msg_id(cls("NSPasteboard"), sel("generalPasteboard"));
    msg_isize(pb, sel("clearContents"));
    let item = msg_id(msg_id(cls("NSPasteboardItem"), sel("alloc")), sel("init"));
    let s = nsstring(text);
    let uti_utf8 = nsstring("public.utf8-plain-text");
    let f_set_str: unsafe extern "C" fn(Id, Sel, Id, Id) -> u8 = mem::transmute(objc_msgSend as *const c_void);
    f_set_str(item, sel("setString:forType:"), s, uti_utf8);
    if concealed {
        let empty = msg_id(cls("NSData"), sel("data"));
        let conc_type = nsstring("org.nspasteboard.ConcealedType");
        let f_set_data: unsafe extern "C" fn(Id, Sel, Id, Id) -> u8 = mem::transmute(objc_msgSend as *const c_void);
        f_set_data(item, sel("setData:forType:"), empty, conc_type);
    }
    let f_arr: unsafe extern "C" fn(Id, Sel, Id) -> Id = mem::transmute(objc_msgSend as *const c_void);
    let arr = f_arr(cls("NSArray"), sel("arrayWithObject:"), item);
    let f_wo: unsafe extern "C" fn(Id, Sel, Id) -> u8 = mem::transmute(objc_msgSend as *const c_void);
    let _ = f_wo(pb, sel("writeObjects:"), arr);
    CFRelease(item);
    msg_isize(pb, sel("changeCount"))
}

unsafe fn restore_pasteboard(saved: Vec<Vec<(Id, Id)>>, expected_cc: isize) {
    let pb = msg_id(cls("NSPasteboard"), sel("generalPasteboard"));
    let cur_cc = msg_isize(pb, sel("changeCount"));
    if cur_cc != expected_cc {
        for pairs in saved {
            for (t, d) in pairs {
                CFRelease(t);
                CFRelease(d);
            }
        }
        return;
    }
    msg_isize(pb, sel("clearContents"));
    if !saved.is_empty() {
        let arr = msg_id(cls("NSMutableArray"), sel("array"));
        let f_add: unsafe extern "C" fn(Id, Sel, Id) = mem::transmute(objc_msgSend as *const c_void);
        for pairs in &saved {
            let item = msg_id(msg_id(cls("NSPasteboardItem"), sel("alloc")), sel("init"));
            let f_set_data: unsafe extern "C" fn(Id, Sel, Id, Id) -> u8 = mem::transmute(objc_msgSend as *const c_void);
            for &(t, d) in pairs {
                f_set_data(item, sel("setData:forType:"), d, t);
            }
            f_add(arr, sel("addObject:"), item);
            CFRelease(item);
        }
        let f_wo: unsafe extern "C" fn(Id, Sel, Id) -> u8 = mem::transmute(objc_msgSend as *const c_void);
        let _ = f_wo(pb, sel("writeObjects:"), arr);
    }
    for pairs in saved {
        for (t, d) in pairs {
            CFRelease(t);
            CFRelease(d);
        }
    }
}

// MARK: - Capture & In-Process Apple Vision OCR

unsafe fn clamped_bounds_rect(w: &WinInfo) -> CGRect {
    let mut best = CGDisplayBounds(CGMainDisplayID());
    let mut ids = [0u32; 16];
    let mut cnt = 0u32;
    if CGGetActiveDisplayList(16, ids.as_mut_ptr(), &mut cnt) == 0 && cnt > 0 {
        let mut best_area = -1.0_f64;
        for &d in &ids[..cnt as usize] {
            let db = CGDisplayBounds(d);
            let x0 = w.x.max(db.origin.x);
            let y0 = w.y.max(db.origin.y);
            let x1 = (w.x + w.width).min(db.origin.x + db.size.width);
            let y1 = (w.y + w.height).min(db.origin.y + db.size.height);
            let area = (x1 - x0).max(0.0) * (y1 - y0).max(0.0);
            if area > best_area {
                best_area = area;
                best = db;
            }
        }
    }
    let x0 = w.x.max(best.origin.x);
    let y0 = w.y.max(best.origin.y);
    let x1 = (w.x + w.width).min(best.origin.x + best.size.width);
    let y1 = (w.y + w.height).min(best.origin.y + best.size.height);
    CGRect {
        origin: CGPoint { x: x0, y: y0 },
        size: CGSize { width: (x1 - x0).max(1.0), height: (y1 - y0).max(1.0) },
    }
}

unsafe fn capture_image(win: Option<&WinInfo>, bounds_mode: bool, full_mode: bool, out_path: &str) -> (bool, &'static str) {
    if CGPreflightScreenCaptureAccess() == 0 {
        return (false, "no_screen_recording_permission");
    }
    let mut cmd = Command::new("/usr/sbin/screencapture");
    if full_mode || win.is_none() {
        cmd.args(["-x", out_path]);
    } else if bounds_mode {
        let cr = clamped_bounds_rect(win.unwrap());
        let rect_arg = format!(
            "{},{},{},{}",
            cr.origin.x.round() as i32,
            cr.origin.y.round() as i32,
            cr.size.width.round() as i32,
            cr.size.height.round() as i32
        );
        cmd.args(["-x", "-R", &rect_arg, out_path]);
    } else {
        let w = win.unwrap();
        cmd.args(["-o", "-x", "-l", &w.window_id.to_string(), out_path]);
    }
    match cmd.status() {
        Ok(st) if st.success() => {
            let _ = fs::set_permissions(out_path, fs::Permissions::from_mode(0o600));
            (true, "screencapture")
        }
        _ => (false, "screencapture_failed"),
    }
}

unsafe fn recognize_ocr_boxes(image_path: &str, frame: CGRect) -> (String, Vec<OCRBox>) {
    let pool = msg_id(msg_id(cls("NSAutoreleasePool"), sel("alloc")), sel("init"));
    let path_ns = nsstring(image_path);
    let url = msg_id_id(cls("NSURL"), sel("fileURLWithPath:"), path_ns);
    let dict = msg_id(cls("NSDictionary"), sel("dictionary"));
    let f_init_url: unsafe extern "C" fn(Id, Sel, Id, Id) -> Id = mem::transmute(objc_msgSend as *const c_void);
    let handler_alloc = msg_id(cls("VNImageRequestHandler"), sel("alloc"));
    let handler = f_init_url(handler_alloc, sel("initWithURL:options:"), url, dict);
    if handler.is_null() {
        msg_void(pool, sel("drain"));
        return (String::new(), Vec::new());
    }

    let req = msg_id(msg_id(cls("VNRecognizeTextRequest"), sel("alloc")), sel("init"));
    let f_set_level: unsafe extern "C" fn(Id, Sel, isize) = mem::transmute(objc_msgSend as *const c_void);
    f_set_level(req, sel("setRecognitionLevel:"), 0); // VNRequestTextRecognitionLevelAccurate = 0
    let f_set_bool: unsafe extern "C" fn(Id, Sel, u8) = mem::transmute(objc_msgSend as *const c_void);
    f_set_bool(req, sel("setUsesLanguageCorrection:"), 1);

    let langs = msg_id(cls("NSMutableArray"), sel("array"));
    for l in ["zh-Hant", "zh-Hans", "en-US", "ja-JP"] {
        msg_id_id(langs, sel("addObject:"), nsstring(l));
    }
    msg_id_id(req, sel("setRecognitionLanguages:"), langs);

    let req_arr = msg_id_id(cls("NSArray"), sel("arrayWithObject:"), req);
    let mut err: Id = ptr::null_mut();
    let f_perf: unsafe extern "C" fn(Id, Sel, Id, *mut Id) -> u8 = mem::transmute(objc_msgSend as *const c_void);
    let ok = f_perf(handler, sel("performRequests:error:"), req_arr, &mut err) != 0;

    let mut lines = Vec::new();
    let mut boxes = Vec::new();
    if ok {
        let results = msg_id(req, sel("results"));
        let count = if results.is_null() { 0 } else { msg_usize(results, sel("count")) };
        let sel_top = sel("topCandidates:");
        let sel_str = sel("string");
        let sel_conf = sel("confidence");
        let sel_bb = sel("boundingBox");
        for i in 0..count {
            let ob = msg_id_usize(results, sel("objectAtIndex:"), i);
            let cands = msg_id_usize(ob, sel_top, 1);
            if cands.is_null() || msg_usize(cands, sel("count")) == 0 {
                continue;
            }
            let top = msg_id_usize(cands, sel("objectAtIndex:"), 0);
            let txt = from_nsstring(msg_id(top, sel_str));
            let f_conf: unsafe extern "C" fn(Id, Sel) -> c_float = mem::transmute(objc_msgSend as *const c_void);
            let conf = f_conf(top, sel_conf);
            let bb = msg_rect(ob, sel_bb);
            let sx = frame.origin.x + bb.origin.x * frame.size.width;
            let sy = frame.origin.y + (1.0 - bb.origin.y - bb.size.height) * frame.size.height;
            let sw = bb.size.width * frame.size.width;
            let sh = bb.size.height * frame.size.height;
            lines.push(txt.clone());
            boxes.push(OCRBox {
                text: txt,
                confidence: conf,
                x: sx.round() as i32,
                y: sy.round() as i32,
                width: sw.round() as i32,
                height: sh.round() as i32,
                mid_x: sx + sw / 2.0,
                mid_y: sy + sh / 2.0,
            });
        }
    }
    CFRelease(req);
    CFRelease(handler);
    msg_void(pool, sel("drain"));
    (lines.join("\n"), boxes)
}

unsafe fn target_frame_for_capture(win: Option<&WinInfo>, bounds_mode: bool, full_mode: bool) -> CGRect {
    if full_mode || win.is_none() {
        CGDisplayBounds(CGMainDisplayID())
    } else if bounds_mode {
        clamped_bounds_rect(win.unwrap())
    } else {
        let w = win.unwrap();
        CGRect {
            origin: CGPoint { x: w.x, y: w.y },
            size: CGSize { width: w.width, height: w.height },
        }
    }
}

unsafe fn target_frame(win: Option<&WinInfo>, full_mode: bool) -> CGRect {
    target_frame_for_capture(win, false, full_mode)
}

// MARK: - CLI Utilities

fn flag_val<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).map(|s| s.as_str())
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FocusMode {
    Never,
    Fallback,
}

fn resolve_focus_mode(args: &[String]) -> FocusMode {
    if has_flag(args, "--no-activate") {
        return FocusMode::Never;
    }
    if let Some(f) = flag_val(args, "--focus") {
        return match f.to_lowercase().as_str() {
            "fallback" | "auto" => FocusMode::Fallback,
            _ => FocusMode::Never,
        };
    }
    if has_flag(args, "--allow-focus-fallback") || has_flag(args, "--fallback-focus") {
        return FocusMode::Fallback;
    }
    FocusMode::Never
}

fn normalize_ellipsis(s: &str) -> String {
    s.trim().replace('…', "...").replace('⋯', "...")
}

fn strip_ellipsis(s: &str) -> String {
    normalize_ellipsis(s).trim_end_matches('.').trim().to_string()
}

fn select_match<'a, T>(items: &'a [T], args: &[String]) -> Option<&'a T> {
    if items.is_empty() {
        return None;
    }
    if has_flag(args, "--last") {
        return items.last();
    }
    if let Some(idx) = flag_val(args, "--index").and_then(|s| s.parse::<usize>().ok()) {
        return items.get(idx);
    }
    items.first()
}

struct PolicyConfig {
    read_only: bool,
    deny_actions: HashSet<String>,
    allow_bundles: HashSet<String>,
    deny_bundles: HashSet<String>,
    safety_guard: bool,
    safety_ack: Option<String>,
    intent: Option<String>,
    audit_log: Option<String>,
}

fn parse_policy_config(args: &[String]) -> PolicyConfig {
    let mut deny_actions: HashSet<String> = HashSet::new();
    if let Some(v) = flag_val(args, "--deny-actions") {
        for item in v.split(',') {
            let t = item.trim().to_lowercase();
            if !t.is_empty() { deny_actions.insert(t); }
        }
    }
    let mut allow_bundles: HashSet<String> = HashSet::new();
    if let Some(v) = flag_val(args, "--allow-bundle") {
        for item in v.split(',') {
            let t = item.trim().to_lowercase();
            if !t.is_empty() { allow_bundles.insert(t); }
        }
    }
    let mut deny_bundles: HashSet<String> = [
        "com.apple.keychainaccess",
        "com.apple.securityagent",
        "com.1password.",
        "com.bitwarden.",
        "com.agilebits.",
    ].iter().map(|s| s.to_string()).collect();
    if let Some(v) = flag_val(args, "--deny-bundle") {
        for item in v.split(',') {
            let t = item.trim().to_lowercase();
            if !t.is_empty() { deny_bundles.insert(t); }
        }
    }
    let safety_guard = has_flag(args, "--safety-guard")
        || env::var("MACAXCTL_SAFETY_GUARD").map(|v| v == "1" || v.eq_ignore_ascii_case("true")).unwrap_or(false);
    let audit_log = flag_val(args, "--audit-log")
        .map(|s| s.to_string())
        .or_else(|| env::var("MACAXCTL_AUDIT_LOG").ok().filter(|s| !s.is_empty()));

    PolicyConfig {
        read_only: has_flag(args, "--read-only"),
        deny_actions,
        allow_bundles,
        deny_bundles,
        safety_guard,
        safety_ack: flag_val(args, "--safety-ack").map(|s| s.to_string()),
        intent: flag_val(args, "--intent").map(|s| s.to_string()),
        audit_log,
    }
}

fn append_audit_log(
    cfg: &PolicyConfig,
    cmd: &str,
    app_name: Option<&str>,
    method: &str,
    focus_restored: bool,
    safety_decision: &str,
    exit_code: i32,
) {
    let Some(ref path) = cfg.audit_log else { return; };
    use std::io::Write;
    let ts = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let line = format!(
        "{{\"ts\":{},\"cmd\":{},\"app\":{},\"intent\":{},\"method\":{},\"focusRestored\":{},\"safetyDecision\":{},\"exitCode\":{}}}\n",
        ts,
        json_escape(cmd),
        json_escape(app_name.unwrap_or("")),
        json_escape(cfg.intent.as_deref().unwrap_or("")),
        json_escape(method),
        focus_restored,
        json_escape(safety_decision),
        exit_code
    );
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = f.write_all(line.as_bytes());
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
}

fn bundle_pattern_matches(bid: &str, pat: &str) -> bool {
    let b = bid.to_lowercase();
    let p = pat.trim().to_lowercase();
    if p.is_empty() || b.is_empty() {
        return false;
    }
    if b == p {
        return true;
    }
    if p.ends_with('.') {
        return b.starts_with(&p);
    }
    b.starts_with(&format!("{}.", p))
}

fn default_verify_dir() -> String {
    if let Ok(v) = env::var("MACAXCTL_OUT_DIR") {
        let t = v.trim();
        if !t.is_empty() {
            return t.to_string();
        }
    }
    let disk1_tmp = "/Volumes/disk1/tmp/visual_verify";
    if std::path::Path::new("/Volumes/disk1/tmp").is_dir() {
        return disk1_tmp.to_string();
    }
    env::temp_dir().join("macaxctl_verify").to_string_lossy().into_owned()
}

fn sanitize_filename_part(s: &str) -> String {
    let out: String = s
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    if out.is_empty() { "app".to_string() } else { out }
}

unsafe fn bundle_id_for_pid(pid: i32) -> String {
    if pid <= 0 {
        return String::new();
    }
    let f_pid: unsafe extern "C" fn(Id, Sel, i32) -> Id = mem::transmute(objc_msgSend as *const c_void);
    let app = f_pid(cls("NSRunningApplication"), sel("runningApplicationWithProcessIdentifier:"), pid);
    if app.is_null() {
        return String::new();
    }
    app_bundle_id(app)
}

unsafe fn enforce_screen_no_denied_bundles(cmd: &str, cfg: &PolicyConfig) {
    let wins = list_visible_windows(None, true);
    let mut checked_pids: HashSet<i32> = HashSet::new();
    for w in wins {
        if w.layer != 0 || w.width < 40.0 || w.height < 40.0 || !checked_pids.insert(w.pid) {
            continue;
        }
        let bid = bundle_id_for_pid(w.pid);
        if !bid.is_empty() && cfg.deny_bundles.iter().any(|p| bundle_pattern_matches(&bid, p)) {
            println!("{{\"ok\":false,\"safetyDecision\":\"blocked\",\"reason\":\"sensitive_bundle_visible_on_screen\",\"bundleId\":{}}}", json_escape(&bid));
            append_audit_log(cfg, cmd, Some(&w.owner), "screen_bundle_blocked", false, "blocked", ExitCode::PolicyBlocked as i32);
            process::exit(ExitCode::PolicyBlocked as i32);
        }
    }
}

fn enforce_capability_and_bundle_ex(cmd: &str, app: Option<&AppInfo>, cfg: &PolicyConfig, force_mutating: bool) {
    let mutating = force_mutating || matches!(cmd, "click" | "key" | "paste" | "menu" | "scroll");
    if mutating && (cfg.read_only || cfg.deny_actions.contains(cmd)) {
        let reason = if cfg.read_only { "read_only_mode" } else { "action_denied_by_policy" };
        println!("{{\"ok\":false,\"safetyDecision\":\"blocked\",\"reason\":{},\"cmd\":{}}}", json_escape(reason), json_escape(cmd));
        append_audit_log(cfg, cmd, app.map(|a| a.localized_name.as_str()), "policy_blocked", false, "blocked", ExitCode::PolicyBlocked as i32);
        process::exit(ExitCode::PolicyBlocked as i32);
    }
    if let Some(a) = app {
        let bid = a.bundle_id.to_lowercase();
        let denied = cfg.deny_bundles.iter().any(|p| bundle_pattern_matches(&bid, p));
        // deny_bundles 永遠優先於 allow_bundles；若同時指定 --allow-bundle，則實施嚴格白名單門禁
        if denied {
            println!("{{\"ok\":false,\"safetyDecision\":\"blocked\",\"reason\":\"sensitive_bundle_blocked\",\"bundleId\":{}}}", json_escape(&a.bundle_id));
            append_audit_log(cfg, cmd, Some(&a.localized_name), "bundle_blocked", false, "blocked", ExitCode::PolicyBlocked as i32);
            process::exit(ExitCode::PolicyBlocked as i32);
        }
        if !cfg.allow_bundles.is_empty() && !cfg.allow_bundles.iter().any(|p| bundle_pattern_matches(&bid, p)) {
            println!("{{\"ok\":false,\"safetyDecision\":\"blocked\",\"reason\":\"bundle_not_in_allowlist\",\"bundleId\":{}}}", json_escape(&a.bundle_id));
            append_audit_log(cfg, cmd, Some(&a.localized_name), "allowlist_blocked", false, "blocked", ExitCode::PolicyBlocked as i32);
            process::exit(ExitCode::PolicyBlocked as i32);
        }
    }
}

fn enforce_capability_and_bundle(cmd: &str, app: Option<&AppInfo>, cfg: &PolicyConfig) {
    enforce_capability_and_bundle_ex(cmd, app, cfg, false);
}

fn compute_ack_token(cmd: &str, app_name: &str, role: &str, title: &str) -> String {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    cmd.hash(&mut h);
    app_name.hash(&mut h);
    role.hash(&mut h);
    title.hash(&mut h);
    format!("ack_{:016x}", h.finish())
}

fn is_destructive_label(label: &str) -> bool {
    let low = label.to_lowercase();
    let kws = [
        "delete", "erase", "remove", "reset", "purchase", "buy", "pay", "submit", "send",
        "刪除", "永久刪除", "清除", "重設", "購買", "付款", "傳送", "送出",
    ];
    kws.iter().any(|k| low.contains(k))
}

fn check_element_safety(cmd: &str, app_name: &str, role: &str, title: &str, desc: &str, cfg: &PolicyConfig) {
    let label = if !title.is_empty() { title } else { desc };
    let is_secure = role == "AXSecureTextField";
    let need_confirm = is_secure || (cfg.safety_guard && is_destructive_label(label));
    if !need_confirm {
        return;
    }
    let expected = compute_ack_token(cmd, app_name, role, label);
    if cfg.safety_ack.as_deref() == Some(expected.as_str()) {
        return;
    }
    let reason = if is_secure { "secure_text_field_requires_confirmation" } else { "destructive_action_requires_confirmation" };
    println!(
        "{{\"ok\":false,\"safetyDecision\":\"require_confirmation\",\"ackToken\":{},\"reason\":{},\"target\":{{\"role\":{},\"title\":{}}}}}",
        json_escape(&expected),
        json_escape(reason),
        json_escape(role),
        json_escape(label)
    );
    append_audit_log(cfg, cmd, Some(app_name), "require_confirmation", false, "require_confirmation", ExitCode::ConfirmationRequired as i32);
    process::exit(ExitCode::ConfirmationRequired as i32);
}

unsafe fn collect_post_state_json(app_name: Option<&str>) -> String {
    let mut f_name = String::new();
    let mut f_pid = 0i32;
    if let Some((pid, app_obj, fw)) = frontmost_app() {
        f_pid = pid;
        f_name = from_nsstring(msg_id(app_obj, sel("localizedName")));
        if !fw.is_null() {
            CFRelease(fw);
        }
        CFRelease(app_obj);
    }
    let modal_detected = if let Some(an) = app_name {
        list_visible_windows(Some(an), true)
            .iter()
            .any(|w| w.layer == 0 && (w.title == "儲存" || w.title == "Save" || w.title.contains("Alert") || w.title.contains("Confirm")))
    } else {
        false
    };
    format!(
        "{{\"frontmostApp\":{},\"frontmostPid\":{},\"modalDetected\":{}}}",
        json_escape(&f_name),
        f_pid,
        modal_detected
    )
}

unsafe fn list_displays_json() -> Vec<String> {
    let mut ids = [0u32; 16];
    let mut cnt = 0u32;
    if CGGetActiveDisplayList(16, ids.as_mut_ptr(), &mut cnt) != 0 {
        return Vec::new();
    }
    let main_id = CGMainDisplayID();
    let mut out = Vec::new();
    for i in 0..(cnt as usize).min(16) {
        let r = CGDisplayBounds(ids[i]);
        out.push(format!(
            "{{\"id\":{},\"main\":{},\"x\":{},\"y\":{},\"width\":{},\"height\":{}}}",
            ids[i], ids[i] == main_id, r.origin.x as i32, r.origin.y as i32, r.size.width as i32, r.size.height as i32
        ));
    }
    out
}

fn print_usage() {
    println!(
        "macaxctl — macOS x86 預設嚴格非奪焦 (Zero-Focus) + fallback 瞬間奪焦歸還雙軌自動化工具 (Rust 零依賴原生實作)
用法:
  macaxctl doctor  [--app <AppName>] [--json]
  macaxctl status  [--app <AppName>] [--all-spaces] [--json]
  macaxctl tree    --app <AppName> [--role AXButton,AXLink,AXStaticText,AXTextField] [--query <text>] [--min-y <px>] [--max-depth <n>] [--scope window|all|menubar] [--json]
  macaxctl click   (--app <AppName> (--title <text> | --ocr-text <text>) [--focus never|fallback] [--allow-focus-fallback] ... | --app <AppName> --nx <0..1000> --ny <0..1000> | --app <AppName> --x <x> --y <y>) [--intent <str>] [--safety-guard] [--safety-ack <token>] [--audit-log <path>] [--json]
  macaxctl key     --app <AppName> --key <name> [--cmd] [--shift] [--opt] [--ctrl] [--focus never|fallback] [--allow-focus-fallback] [--intent <str>] [--json]
                   支援按鍵: a..z, 0..9, enter/return, tab, space, backspace/delete, esc, left/right/up/down, home, end, pageup, pagedown, comma(,), period(.), slash(/), minus(-), equal(=)
  macaxctl paste   --app <AppName> (--text <str> | --stdin) [--title <inputTitle> ...] [--submit] [--restore-clipboard] [--concealed] [--focus never|fallback] [--allow-focus-fallback] [--intent <str>] [--json]
  macaxctl menu    --app <AppName> --path \"選單>項目\" [--delimiter \">\"] [--focus never|fallback] [--allow-focus-fallback] [--intent <str>] [--json]
  macaxctl scroll  --app <AppName> [--dy <-8>] [--dx <0>] [--repeat <1>] [--x <x> --y <y> | --nx <0..1000> --ny <0..1000>] [--focus never|fallback] [--allow-focus-fallback] [--intent <str>] [--json]
  macaxctl wait    --app <AppName> (--appear <text> | --disappear <text>) [--role ...] [--scope window|all] [--contains] [--auto-press \"一律允許,允許\"] [--timeout 45] [--interval 2] [--tail 25] [--capture-out <pngPath>] [--json]
  macaxctl capture --app <AppName> [--out <pngPath>] [--ocr] [--boxes] [--bounds | --full] [--json]
說明:
  預設一律為非奪焦 (never)；已禁用 --force-focus / --no-restore-focus / --focus always / --mode cgevent / --activate。"
    );
}

// MARK: - Main Entrypoint

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        print_usage();
        process::exit(ExitCode::Ok as i32);
    }
    let cmd = args[0].as_str();
    let as_json = has_flag(&args, "--json");
    let no_auto_fallback = has_flag(&args, "--no-auto-fallback");
    let policy = parse_policy_config(&args);
    enforce_capability_and_bundle(cmd, None, &policy);

    let forced_flag = if has_flag(&args, "--force-focus") {
        Some("--force-focus")
    } else if has_flag(&args, "--no-restore-focus") {
        Some("--no-restore-focus")
    } else if has_flag(&args, "--activate") {
        Some("--activate")
    } else if flag_val(&args, "--focus").map(|v| v.eq_ignore_ascii_case("always")).unwrap_or(false) {
        Some("--focus always")
    } else if flag_val(&args, "--mode").map(|v| v.eq_ignore_ascii_case("cgevent")).unwrap_or(false) {
        Some("--mode cgevent")
    } else {
        None
    };
    if let Some(bad) = forced_flag {
        if as_json {
            println!(
                "{{\"ok\":false,\"safetyDecision\":\"blocked\",\"reason\":\"forced_focus_disabled\",\"flag\":{},\"cmd\":{}}}",
                json_escape(bad),
                json_escape(cmd)
            );
        }
        eprintln!("ERROR: 已禁用強制奪取焦點旗標 '{}'（預設嚴格非奪焦；僅允許 --focus fallback / --allow-focus-fallback 於失敗時瞬間奪焦並立刻歸還）", bad);
        append_audit_log(&policy, cmd, flag_val(&args, "--app"), "forced_focus_blocked", false, "blocked", ExitCode::PolicyBlocked as i32);
        process::exit(ExitCode::PolicyBlocked as i32);
    }
    if let Some(f) = flag_val(&args, "--focus") {
        let low = f.to_lowercase();
        if !matches!(low.as_str(), "never" | "fallback" | "auto") {
            eprintln!("ERROR: 不支援的 --focus 值 '{}'（僅允許 never | fallback | auto）", f);
            process::exit(ExitCode::Error as i32);
        }
    }

    unsafe {
        match cmd {
            "doctor" => {
                let trusted = AXIsProcessTrusted() != 0;
                let sc_ok = CGPreflightScreenCaptureAccess() != 0;
                let displays = list_displays_json();
                let mut app_diag = String::from("null");
                if let Some(an) = flag_val(&args, "--app") {
                    if let Some(app) = find_app(an) {
                        let ax_app = AXUIElementCreateApplication(app.pid);
                        enable_web_accessibility(ax_app);
                        let wins = visible_main_windows(an);
                        let all_wins = list_visible_windows(Some(an), false);
                        app_diag = format!(
                            "{{\"found\":true,\"pid\":{},\"bundleId\":{},\"localizedName\":{},\"visibleMainWindows\":{},\"totalWindows\":{}}}",
                            app.pid,
                            json_escape(&app.bundle_id),
                            json_escape(&app.localized_name),
                            wins.len(),
                            all_wins.len()
                        );
                        CFRelease(ax_app);
                        CFRelease(app.obj);
                    } else {
                        app_diag = "{\"found\":false}".to_string();
                    }
                }
                if as_json {
                    println!(
                        "{{\"ok\":true,\"arch\":{},\"axTrusted\":{},\"screenRecording\":{},\"displays\":[{}],\"app\":{}}}",
                        json_escape(env::consts::ARCH),
                        trusted,
                        sc_ok,
                        displays.join(","),
                        app_diag
                    );
                } else {
                    println!("arch={} axTrusted={} screenRecording={} displays={} app={}", env::consts::ARCH, trusted, sc_ok, displays.len(), app_diag);
                }
            }

            "status" => {
                let trusted = AXIsProcessTrusted() != 0;
                let app_filter = flag_val(&args, "--app");
                let all_spaces = has_flag(&args, "--all-spaces");
                let wins = list_visible_windows(app_filter, !all_spaces);
                if as_json {
                    let w_json: Vec<String> = wins.iter().map(|w| w.to_json()).collect();
                    println!("{{\"axTrusted\":{},\"windows\":[{}]}}", trusted, w_json.join(","));
                } else {
                    println!("AXIsProcessTrusted: {}", trusted);
                    for w in wins {
                        println!(
                            "WIN id={} pid={} layer={} owner=\"{}\" title=\"{}\" rect=({},{},{},{})",
                            w.window_id, w.pid, w.layer, w.owner, w.title, w.x as i32, w.y as i32, w.width as i32, w.height as i32
                        );
                    }
                }
            }

            "tree" => {
                let Some(app_name) = flag_val(&args, "--app") else {
                    eprintln!("ERROR: --app 必填");
                    process::exit(ExitCode::Error as i32);
                };
                let Some(app) = find_app(app_name) else {
                    eprintln!("ERROR: 找不到運行中的目標 App '{}'", app_name);
                    process::exit(ExitCode::Error as i32);
                };
                enforce_capability_and_bundle(cmd, Some(&app), &policy);
                let ax_app = AXUIElementCreateApplication(app.pid);
                enable_web_accessibility(ax_app);
                thread::sleep(Duration::from_millis(150));

                let scope = flag_val(&args, "--scope").unwrap_or("window");
                let role_str = flag_val(&args, "--role").unwrap_or("AXButton,AXLink,AXStaticText,AXTextField");
                let roles: HashSet<String> = role_str.split(',').map(|s| s.trim().to_string()).collect();
                let query = flag_val(&args, "--query");
                let top_win = visible_main_windows(app_name).into_iter().next();
                let min_y = default_min_y(flag_val(&args, "--min-y"), Some(&app), app_name, scope, top_win.as_ref().map(|w| w.y));
                let max_depth = flag_val(&args, "--max-depth").and_then(|s| s.parse().ok()).unwrap_or(38usize).min(64);
                let require_rect = scope != "menubar";

                let mut found = Vec::new();
                for root in collect_roots(ax_app, scope) {
                    walk_ax(root, 0, max_depth, Some(&roles), query, min_y, require_rect, &mut found);
                    CFRelease(root);
                }
                if as_json {
                    let arr: Vec<String> = found.iter().map(|(_, it)| it.to_json()).collect();
                    println!("[{}]", arr.join(","));
                } else {
                    for (_, it) in &found {
                        println!(
                            "d={} {} title={} desc={} val={} rect=({},{},{},{}) mid=({},{})",
                            it.depth, it.role, it.title, it.desc, it.value, it.x, it.y, it.width, it.height, it.mid_x, it.mid_y
                        );
                    }
                }
                free_ax_matches(found);
                CFRelease(ax_app);
                CFRelease(app.obj);
            }

            "click" => {
                let coord_xy: Option<(f64, f64, bool)> = if let (Some(nxs), Some(nys)) = (flag_val(&args, "--nx"), flag_val(&args, "--ny")) {
                    let (Ok(nx), Ok(ny)) = (nxs.parse::<f64>(), nys.parse::<f64>()) else {
                        eprintln!("ERROR: 無效的 --nx/--ny 歸一化座標");
                        process::exit(ExitCode::Error as i32);
                    };
                    let Some(app_name) = flag_val(&args, "--app") else {
                        eprintln!("ERROR: --nx/--ny 需要配合 --app <AppName> 綁定視窗矩形");
                        process::exit(ExitCode::Error as i32);
                    };
                    let win = visible_main_windows(app_name).into_iter().next().or_else(|| {
                        list_visible_windows(Some(app_name), false)
                            .into_iter()
                            .find(|w| w.layer == 0 && w.width >= 100.0 && w.height >= 100.0)
                    });
                    let frame = target_frame(win.as_ref(), win.is_none());
                    let nx_c = nx.clamp(0.0, 1000.0);
                    let ny_c = ny.clamp(0.0, 1000.0);
                    let px = frame.origin.x + (nx_c / 1000.0 * frame.size.width).round();
                    let py = frame.origin.y + (ny_c / 1000.0 * frame.size.height).round();
                    Some((px, py, true))
                } else if let (Some(xs), Some(ys)) = (flag_val(&args, "--x"), flag_val(&args, "--y")) {
                    let (Ok(x), Ok(y)) = (xs.parse::<f64>(), ys.parse::<f64>()) else {
                        eprintln!("ERROR: 無效的座標");
                        process::exit(ExitCode::Error as i32);
                    };
                    Some((x, y, false))
                } else {
                    None
                };

                if let Some((x, y, is_norm)) = coord_xy {
                    let fmode = resolve_focus_mode(&args);
                    let coord_tag = if is_norm { "cgevent_norm" } else { "cgevent" };
                    if let Some(app_name) = flag_val(&args, "--app") {
                        if let Some(app) = find_app(app_name) {
                            enforce_capability_and_bundle(cmd, Some(&app), &policy);
                            CFRelease(app.obj);
                        }
                    }
                    if fmode == FocusMode::Never {
                        if let Some(app_name) = flag_val(&args, "--app") {
                            if let Some(app) = find_app(app_name) {
                                let ok = post_mouse_to_pid(app.pid, x, y);
                                let ps = collect_post_state_json(Some(app_name));
                                append_audit_log(&policy, cmd, Some(app_name), "postToPid", false, "allowed", if ok { 0 } else { ExitCode::FocusFailed as i32 });
                                println!("{{\"ok\":{},\"method\":\"postToPid\",\"x\":{},\"y\":{},\"focusRestored\":false,\"postState\":{}}}", ok, x, y, ps);
                                CFRelease(app.obj);
                                process::exit(if ok { ExitCode::Ok as i32 } else { ExitCode::FocusFailed as i32 });
                            }
                        }
                        eprintln!("ERROR: 預設非奪焦模式下禁止純全域座標點擊，請指定 --app");
                        process::exit(ExitCode::FocusFailed as i32);
                    }
                    let Some(app_name) = flag_val(&args, "--app") else {
                        eprintln!("ERROR: fallback 座標點擊仍必須指定 --app 以進行 Hit-Test 與焦點還原");
                        process::exit(ExitCode::FocusFailed as i32);
                    };
                    let Some(app) = find_app(app_name) else {
                        eprintln!("ERROR: 找不到運行中的目標 App '{}'", app_name);
                        process::exit(ExitCode::Error as i32);
                    };
                    let ax_app = AXUIElementCreateApplication(app.pid);
                    if let Some(code) = prepare_focus_steal(&app, ax_app, true) {
                        process::exit(code as i32);
                    }
                    if let Some(hpid) = hit_test_top_pid(x, y) {
                        if hpid != app.pid {
                            let _ = finish_focus_steal();
                            eprintln!("ERROR: 座標 ({},{}) 最上層視窗屬於 PID={} 而非目標 PID={}", x, y, hpid, app.pid);
                            process::exit(ExitCode::FocusFailed as i32);
                        }
                    }
                    click_point(x, y);
                    let restored = finish_focus_steal();
                    CFRelease(ax_app);
                    CFRelease(app.obj);
                    let ps = collect_post_state_json(Some(app_name));
                    append_audit_log(&policy, cmd, Some(app_name), coord_tag, restored, "allowed", 0);
                    println!("{{\"ok\":true,\"method\":{},\"x\":{},\"y\":{},\"focusRestored\":{},\"postState\":{}}}", json_escape(coord_tag), x, y, restored, ps);
                    process::exit(ExitCode::Ok as i32);
                }

                let ocr_only = flag_val(&args, "--ocr-text");
                let title_target = flag_val(&args, "--title").or(ocr_only);
                let (Some(app_name), Some(target_text)) = (flag_val(&args, "--app"), title_target) else {
                    eprintln!("ERROR: 需要 (--app + --title/--ocr-text) 或 (--nx + --ny) 或 (--x + --y)");
                    process::exit(ExitCode::Error as i32);
                };
                let Some(app) = find_app(app_name) else {
                    eprintln!("ERROR: 找不到運行中的目標 App '{}'", app_name);
                    process::exit(ExitCode::Error as i32);
                };
                enforce_capability_and_bundle(cmd, Some(&app), &policy);
                let ax_app = AXUIElementCreateApplication(app.pid);
                enable_web_accessibility(ax_app);

                let click_mode = flag_val(&args, "--mode").unwrap_or("auto");
                let fmode = resolve_focus_mode(&args);
                let scope = flag_val(&args, "--scope").unwrap_or("window");
                let top_win = visible_main_windows(app_name).into_iter().next();
                let min_y = default_min_y(flag_val(&args, "--min-y"), Some(&app), app_name, scope, top_win.as_ref().map(|w| w.y));
                let contains_match = has_flag(&args, "--contains");
                let fallback_ocr = has_flag(&args, "--fallback-ocr") || ocr_only.is_some();
                let expect_appear = flag_val(&args, "--expect-appear");
                let expect_disappear = flag_val(&args, "--expect-disappear");

                if ocr_only.is_none() {
                    let role_str = flag_val(&args, "--role").unwrap_or("AXButton,AXLink");
                    let roles: HashSet<String> = role_str.split(',').map(|s| s.trim().to_string()).collect();
                    let require_rect = scope != "menubar";

                    let mut found = Vec::new();
                    for root in collect_roots(ax_app, scope) {
                        walk_ax(root, 0, 38, Some(&roles), None, min_y, require_rect, &mut found);
                        CFRelease(root);
                    }
                    if found.is_empty() && is_browser_app(Some(&app), app_name) {
                        thread::sleep(Duration::from_millis(250));
                        for root in collect_roots(ax_app, scope) {
                            walk_ax(root, 0, 38, Some(&roles), None, min_y, require_rect, &mut found);
                            CFRelease(root);
                        }
                    }

                    let matched_refs: Vec<&(AXUIElementRef, AXItem)> = found
                        .iter()
                        .filter(|(_, it)| match_field(it, target_text, contains_match))
                        .collect();
                    if let Some(&&(el, ref item)) = select_match(&matched_refs, &args) {
                        check_element_safety(cmd, app_name, &item.role, &item.title, &item.desc, &policy);
                        {
                            let before = capture_signature(ax_app, scope, el);
                            let err = ax_press(el);
                            if err == K_AX_ERROR_SUCCESS {
                                let (changed, disappeared) = wait_for_state_change(
                                    &before, ax_app, scope, el, &roles, target_text, contains_match,
                                    min_y, require_rect, expect_appear, expect_disappear, 0.65,
                                );
                                if changed || disappeared || click_mode == "ax" || item.role == "AXMenuItem" || item.role == "AXMenuBarItem" {
                                    let ver = if changed || disappeared { "true" } else { "ax_accepted" };
                                    let ps = collect_post_state_json(Some(app_name));
                                    append_audit_log(&policy, cmd, Some(app_name), "axpress", false, "allowed", 0);
                                    println!(
                                        "{{\"ok\":true,\"method\":\"axpress\",\"verified\":{},\"focusRestored\":false,\"clicked\":{},\"postState\":{}}}",
                                        json_escape(ver),
                                        item.to_json(),
                                        ps
                                    );
                                    free_ax_matches(found);
                                    CFRelease(ax_app);
                                    CFRelease(app.obj);
                                    process::exit(ExitCode::Ok as i32);
                                }
                                if no_auto_fallback {
                                    eprintln!("ERROR: AXPress 無可觀測變化且 --no-auto-fallback 已啟用");
                                    process::exit(ExitCode::Uncertain as i32);
                                }
                                if fmode == FocusMode::Never {
                                    eprintln!("ERROR: 預設非奪焦模式下 AXPress 無變化，禁止奪焦 fallback（若需降級瞬間奪焦並立即歸還，請傳入 --focus fallback / --allow-focus-fallback）");
                                    process::exit(ExitCode::FocusFailed as i32);
                                }
                            } else if click_mode == "ax" || fmode == FocusMode::Never {
                                eprintln!("ERROR: AXPress 失敗 (code={}) for '{}'（預設非奪焦模式禁止奪焦；若需 fallback 請傳入 --focus fallback）", err, target_text);
                                process::exit(ExitCode::NotFound as i32);
                            }
                            // 僅當 err == K_AX_ERROR_SUCCESS 才檢查是否延遲消失（避免 AXPress 失敗時誤報 axpress_delayed）
                            if err == K_AX_ERROR_SUCCESS
                                && !element_still_present(ax_app, scope, &roles, target_text, contains_match, min_y, require_rect)
                            {
                                let ps = collect_post_state_json(Some(app_name));
                                append_audit_log(&policy, cmd, Some(app_name), "axpress_delayed", false, "allowed", 0);
                                println!(
                                    "{{\"ok\":true,\"method\":\"axpress_delayed\",\"verified\":\"true\",\"focusRestored\":false,\"clicked\":{},\"postState\":{}}}",
                                    item.to_json(),
                                    ps
                                );
                                free_ax_matches(found);
                                CFRelease(ax_app);
                                CFRelease(app.obj);
                                process::exit(ExitCode::Ok as i32);
                            }
                        }

                        if item.width <= 0 || item.height <= 0 {
                            eprintln!("ERROR: 元件無可見座標且 AXPress 未生效: '{}'", target_text);
                            process::exit(ExitCode::FocusFailed as i32);
                        }
                        if let Some(code) = prepare_focus_steal(&app, ax_app, true) {
                            process::exit(code as i32);
                        }
                        let guard = FocusGuard::new();
                        let fresh = ax_rect(el);
                        let cx = if fresh.size.width > 0.0 { fresh.mid_x() } else { item.mid_x };
                        let cy = if fresh.size.height > 0.0 { fresh.mid_y() } else { item.mid_y };
                        if let Some(hpid) = hit_test_top_pid(cx, cy) {
                            if hpid != app.pid {
                                let _ = guard.finish();
                                eprintln!("ERROR: 座標 ({},{}) 最上層視窗屬於 PID={} 而非目標 PID={}", cx, cy, hpid, app.pid);
                                process::exit(ExitCode::FocusFailed as i32);
                            }
                        }
                        click_point(cx, cy);
                        let restored = guard.finish();
                        let ps = collect_post_state_json(Some(app_name));
                        append_audit_log(&policy, cmd, Some(app_name), "cgevent_restore", restored, "allowed", 0);
                        println!(
                            "{{\"ok\":true,\"method\":\"cgevent_restore\",\"verified\":\"hid_sent\",\"focusRestored\":{},\"clicked\":{},\"postState\":{}}}",
                            restored,
                            item.to_json(),
                            ps
                        );
                        free_ax_matches(found);
                        CFRelease(ax_app);
                        CFRelease(app.obj);
                        process::exit(ExitCode::Ok as i32);
                    }
                    free_ax_matches(found);
                }

                if fallback_ocr {
                    let win = visible_main_windows(app_name).into_iter().next().or_else(|| {
                        list_visible_windows(Some(app_name), false)
                            .into_iter()
                            .find(|w| w.layer == 0 && w.width >= 100.0 && w.height >= 100.0)
                    });
                    let tmp_dir = default_verify_dir();
                    let _ = fs::create_dir_all(&tmp_dir);
                    let tmp_shot = format!("{}/ocr_click_rs_{}.png", tmp_dir, process::id());
                    let (cap_ok, _) = capture_image(win.as_ref(), false, win.is_none(), &tmp_shot);
                    if cap_ok {
                        let frame = target_frame(win.as_ref(), win.is_none());
                        let (_, boxes) = recognize_ocr_boxes(&tmp_shot, frame);
                        let _ = fs::remove_file(&tmp_shot);
                        let ocr_matches: Vec<&OCRBox> = boxes
                            .iter()
                            .filter(|b| {
                                b.y >= min_y as i32
                                    && if contains_match {
                                        b.text.to_lowercase().contains(&target_text.to_lowercase())
                                    } else {
                                        b.text == target_text
                                    }
                            })
                            .collect();
                        if let Some(&hit_box) = select_match(&ocr_matches, &args) {
                            check_element_safety(cmd, app_name, "AXOCRText", &hit_box.text, "", &policy);
                            if fmode == FocusMode::Never {
                                if is_browser_app(Some(&app), app_name) {
                                    eprintln!("ERROR: 預設非奪焦模式下禁止對瀏覽器送出前景 OCR 點擊；如需降級瞬間奪焦並立即歸還，請傳入 --focus fallback / --allow-focus-fallback");
                                    process::exit(ExitCode::FocusFailed as i32);
                                }
                                let ok = post_mouse_to_pid(app.pid, hit_box.mid_x, hit_box.mid_y);
                                append_audit_log(&policy, cmd, Some(app_name), "postToPid_ocr", false, "allowed", if ok { 0 } else { ExitCode::FocusFailed as i32 });
                                println!(
                                    "{{\"ok\":{},\"mode\":\"ocr_fallback\",\"method\":\"postToPid_ocr\",\"focusRestored\":false,\"clicked\":{}}}",
                                    ok,
                                    hit_box.to_json()
                                );
                                process::exit(if ok { ExitCode::Ok as i32 } else { ExitCode::FocusFailed as i32 });
                            }
                            if let Some(code) = prepare_focus_steal(&app, ax_app, true) {
                                process::exit(code as i32);
                            }
                            let guard = FocusGuard::new();
                            if let Some(hpid) = hit_test_top_pid(hit_box.mid_x, hit_box.mid_y) {
                                if hpid != app.pid {
                                    let _ = guard.finish();
                                    eprintln!("ERROR: OCR 命中座標被 PID={} 遮蔽，中止點擊", hpid);
                                    process::exit(ExitCode::FocusFailed as i32);
                                }
                            }
                            click_point(hit_box.mid_x, hit_box.mid_y);
                            let restored = guard.finish();
                            append_audit_log(&policy, cmd, Some(app_name), "ocr_restore", restored, "allowed", 0);
                            println!(
                                "{{\"ok\":true,\"mode\":\"ocr_fallback\",\"method\":\"ocr_restore\",\"focusRestored\":{},\"clicked\":{}}}",
                                restored,
                                hit_box.to_json()
                            );
                            process::exit(ExitCode::Ok as i32);
                        }
                    } else {
                        let _ = fs::remove_file(&tmp_shot);
                    }
                }

                eprintln!("ERROR: 找不到符合 '{}' 的可點擊元素", target_text);
                process::exit(ExitCode::NotFound as i32);
            }

            "key" => {
                let (Some(app_name), Some(kname)) = (flag_val(&args, "--app"), flag_val(&args, "--key")) else {
                    eprintln!("ERROR: 需要 --app 與 --key");
                    process::exit(ExitCode::Error as i32);
                };
                let (Some(app), Some(code)) = (find_app(app_name), key_code(kname)) else {
                    eprintln!("ERROR: 無效的 --app 或 --key");
                    process::exit(ExitCode::Error as i32);
                };
                enforce_capability_and_bundle(cmd, Some(&app), &policy);
                let ax_app = AXUIElementCreateApplication(app.pid);
                let fmode = resolve_focus_mode(&args);
                let mut flags = 0u64;
                if has_flag(&args, "--cmd") { flags |= K_CG_EVENT_FLAG_MASK_COMMAND; }
                if has_flag(&args, "--shift") { flags |= K_CG_EVENT_FLAG_MASK_SHIFT; }
                if has_flag(&args, "--opt") || has_flag(&args, "--alt") { flags |= K_CG_EVENT_FLAG_MASK_ALTERNATE; }
                if has_flag(&args, "--ctrl") { flags |= K_CG_EVENT_FLAG_MASK_CONTROL; }

                {
                    let b_wins = ax_children(ax_app, "AXWindows");
                    let b_cnt = b_wins.len();
                    let b_title = b_wins.first().map(|&w| ax_str(w, "AXTitle")).unwrap_or_default();
                    for w in b_wins { CFRelease(w); }

                    send_key(code, flags, Some(app.pid));
                    thread::sleep(Duration::from_millis(150));
                    let terminated = msg_bool(app.obj, sel("isTerminated"));
                    let (a_cnt, a_title) = if terminated {
                        (0, String::new())
                    } else {
                        let aw = ax_children(ax_app, "AXWindows");
                        let c = aw.len();
                        let t = aw.first().map(|&w| ax_str(w, "AXTitle")).unwrap_or_default();
                        for w in aw { CFRelease(w); }
                        (c, t)
                    };
                    if terminated || a_cnt != b_cnt || a_title != b_title || fmode == FocusMode::Never || !is_browser_app(Some(&app), app_name) {
                        append_audit_log(&policy, cmd, Some(app_name), "postToPid", false, "allowed", 0);
                        println!(
                            "{{\"ok\":true,\"key\":{},\"cmd\":{},\"method\":\"postToPid\",\"focusRestored\":false}}",
                            json_escape(kname),
                            has_flag(&args, "--cmd")
                        );
                        CFRelease(ax_app);
                        CFRelease(app.obj);
                        process::exit(ExitCode::Ok as i32);
                    }
                }

                if let Some(ec) = prepare_focus_steal(&app, ax_app, true) {
                    process::exit(ec as i32);
                }
                let guard = FocusGuard::new();
                send_key(code, flags, None);
                let restored = guard.finish();
                append_audit_log(&policy, cmd, Some(app_name), "cgevent_restore", restored, "allowed", 0);
                println!(
                    "{{\"ok\":true,\"key\":{},\"cmd\":{},\"method\":\"cgevent_restore\",\"focusRestored\":{}}}",
                    json_escape(kname),
                    has_flag(&args, "--cmd"),
                    restored
                );
            }

            "paste" => {
                let Some(app_name) = flag_val(&args, "--app") else {
                    eprintln!("ERROR: --app 必填");
                    process::exit(ExitCode::Error as i32);
                };
                let Some(app) = find_app(app_name) else {
                    eprintln!("ERROR: 找不到目標 App '{}'", app_name);
                    process::exit(ExitCode::Error as i32);
                };
                enforce_capability_and_bundle(cmd, Some(&app), &policy);
                let raw_text = if let Some(t) = flag_val(&args, "--text") {
                    t.to_string()
                } else if has_flag(&args, "--stdin") {
                    let mut buf = String::new();
                    let _ = std::io::stdin().read_to_string(&mut buf);
                    buf
                } else {
                    eprintln!("ERROR: 需要 --text <str> 或 --stdin");
                    process::exit(ExitCode::Error as i32);
                };

                let parsed_xy: Option<(f64, f64)> = match (flag_val(&args, "--x"), flag_val(&args, "--y")) {
                    (Some(xs), Some(ys)) => {
                        let (Ok(x), Ok(y)) = (xs.parse::<f64>(), ys.parse::<f64>()) else {
                            eprintln!("ERROR: 無效的 --x/--y 座標");
                            process::exit(ExitCode::Error as i32);
                        };
                        Some((x, y))
                    }
                    (None, None) => None,
                    _ => {
                        eprintln!("ERROR: --x 與 --y 必須同時提供");
                        process::exit(ExitCode::Error as i32);
                    }
                };

                let ax_app = AXUIElementCreateApplication(app.pid);
                enable_web_accessibility(ax_app);
                let fmode = resolve_focus_mode(&args);
                let submitted = has_flag(&args, "--submit");
                let restore_pb = has_flag(&args, "--restore-clipboard");
                let concealed = has_flag(&args, "--concealed");

                // 前置查找目標輸入框並完成 check_element_safety（嚴禁於奪焦後才 Exit 15 導致焦點未歸還）
                let mut pre_click_pt: Option<(f64, f64)> = parsed_xy;
                if pre_click_pt.is_none() {
                    if let Some(in_title) = flag_val(&args, "--title") {
                        let role_str = flag_val(&args, "--role").unwrap_or("AXTextArea,AXTextField,AXButton");
                        let roles: HashSet<String> = role_str.split(',').map(|s| s.trim().to_string()).collect();
                        let top_win = visible_main_windows(app_name).into_iter().next();
                        let min_y = default_min_y(flag_val(&args, "--min-y"), Some(&app), app_name, "window", top_win.as_ref().map(|w| w.y));
                        let contains_match = has_flag(&args, "--contains");
                        let mut found = Vec::new();
                        for r in collect_roots(ax_app, "window") {
                            walk_ax(r, 0, 38, Some(&roles), None, min_y, false, &mut found);
                            CFRelease(r);
                        }
                        let m: Vec<&(AXUIElementRef, AXItem)> = found.iter().filter(|(_, it)| match_field(it, in_title, contains_match)).collect();
                        let picked = select_match(&m, &args);
                        if let Some(&&(el, ref it)) = picked {
                            check_element_safety(cmd, app_name, &it.role, &it.title, &it.desc, &policy);
                            if !submitted {
                                let kv = cfstr("AXValue");
                                let cftxt = cfstr(&raw_text);
                                let err = AXUIElementSetAttributeValue(el, kv, cftxt);
                                CFRelease(kv);
                                CFRelease(cftxt);
                                if err == K_AX_ERROR_SUCCESS {
                                    thread::sleep(Duration::from_millis(100));
                                    let readback = ax_str(el, "AXValue");
                                    let prefix: String = raw_text.chars().take(24).collect();
                                    if it.role == "AXSecureTextField" || readback.contains(&prefix) {
                                        append_audit_log(&policy, cmd, Some(app_name), "axvalue", false, "allowed", 0);
                                        println!("{{\"ok\":true,\"chars\":{},\"submitted\":false,\"method\":\"axvalue\",\"focusRestored\":false}}", raw_text.chars().count());
                                        free_ax_matches(found);
                                        CFRelease(ax_app);
                                        CFRelease(app.obj);
                                        process::exit(ExitCode::Ok as i32);
                                    }
                                }
                            }
                            if it.width > 0 && it.height > 0 {
                                let cx = if it.width > 260 { it.x as f64 + (it.width as f64 * 0.3).min(180.0) } else { it.mid_x };
                                pre_click_pt = Some((cx, it.mid_y));
                            }
                            free_ax_matches(found);
                        } else {
                            free_ax_matches(found);
                            if fmode != FocusMode::Never {
                                eprintln!("ERROR: 找不到輸入框 '{}'", in_title);
                                process::exit(ExitCode::NotFound as i32);
                            }
                        }
                    }
                }

                if fmode == FocusMode::Never {
                    eprintln!("ERROR: 預設非奪焦模式下禁止前景 Cmd+V 貼上（如需降級瞬間奪焦並立即歸還，請傳入 --focus fallback / --allow-focus-fallback）");
                    process::exit(ExitCode::FocusFailed as i32);
                }

                if let Some(ec) = prepare_focus_steal(&app, ax_app, true) {
                    process::exit(ec as i32);
                }
                let guard = FocusGuard::new();

                if let Some((cx, cy)) = pre_click_pt {
                    if let Some(hpid) = hit_test_top_pid(cx, cy) {
                        if hpid != app.pid {
                            let _ = guard.finish();
                            eprintln!("ERROR: 座標 ({},{}) 最上層視窗屬於 PID={} 而非目標 PID={}", cx, cy, hpid, app.pid);
                            process::exit(ExitCode::FocusFailed as i32);
                        }
                    }
                    click_point(cx, cy);
                    thread::sleep(Duration::from_millis(200));
                }

                let pool = msg_id(msg_id(cls("NSAutoreleasePool"), sel("alloc")), sel("init"));
                let backup = if restore_pb { backup_pasteboard() } else { Vec::new() };
                let expected_cc = write_pasteboard_text(&raw_text, concealed);
                send_key(9, K_CG_EVENT_FLAG_MASK_COMMAND, None); // Cmd+V
                thread::sleep(Duration::from_millis(350));
                if submitted {
                    send_key(36, 0, None);
                    thread::sleep(Duration::from_millis(200));
                }
                if restore_pb {
                    restore_pasteboard(backup, expected_cc);
                }
                msg_void(pool, sel("drain"));
                let restored = guard.finish();
                CFRelease(ax_app);
                CFRelease(app.obj);
                append_audit_log(&policy, cmd, Some(app_name), "paste_restore", restored, "allowed", 0);
                println!(
                    "{{\"ok\":true,\"chars\":{},\"submitted\":{},\"method\":\"paste_restore\",\"focusRestored\":{}}}",
                    raw_text.chars().count(),
                    submitted,
                    restored
                );
            }

            "menu" => {
                let (Some(app_name), Some(path_str)) = (flag_val(&args, "--app"), flag_val(&args, "--path")) else {
                    eprintln!("ERROR: 需要 --app 與 --path");
                    process::exit(ExitCode::Error as i32);
                };
                let Some(app) = find_app(app_name) else {
                    eprintln!("ERROR: 找不到目標 App '{}'", app_name);
                    process::exit(ExitCode::Error as i32);
                };
                enforce_capability_and_bundle(cmd, Some(&app), &policy);
                let delim = flag_val(&args, "--delimiter").unwrap_or(">");
                let parts: Vec<&str> = path_str.split(delim).map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
                if parts.is_empty() {
                    eprintln!("ERROR: --path 格式無效");
                    process::exit(ExitCode::Error as i32);
                }

                let ax_app = AXUIElementCreateApplication(app.pid);
                let fmode = resolve_focus_mode(&args);
                let mut did_steal = false;

                let run_menu = || -> Result<Vec<String>, String> {
                    let Some(mb) = ax_attr(ax_app, "AXMenuBar") else {
                        return Err("找不到目標 App 的系統選單列 (AXMenuBar)".into());
                    };
                    let mut container = mb;
                    let mut traversed = Vec::new();
                    for (idx, seg) in parts.iter().enumerate() {
                        let is_leaf = idx + 1 == parts.len();
                        let norm_seg = normalize_ellipsis(seg);
                        let bare_seg = strip_ellipsis(seg);
                        let children = ax_children(container, "AXChildren");
                        if children.is_empty() {
                            CFRelease(container);
                            if !traversed.is_empty() { send_key(53, 0, Some(app.pid)); }
                            return Err(format!("選單節點無子項，停在 '{}'", seg));
                        }
                        let mut hit: Option<(AXUIElementRef, String)> = None;
                        for &c in &children {
                            let t = ax_str(c, "AXTitle");
                            if t == *seg || normalize_ellipsis(&t) == norm_seg || (!bare_seg.is_empty() && strip_ellipsis(&t) == bare_seg) {
                                CFRetain(c);
                                hit = Some((c, t));
                                break;
                            }
                        }
                        if hit.is_none() {
                            for &c in &children {
                                let t = ax_str(c, "AXTitle");
                                if !t.is_empty() && normalize_ellipsis(&t).to_lowercase().contains(&bare_seg.to_lowercase()) {
                                    CFRetain(c);
                                    hit = Some((c, t));
                                    break;
                                }
                            }
                        }
                        for c in children { CFRelease(c); }
                        let Some((chosen, hit_title)) = hit else {
                            CFRelease(container);
                            if !traversed.is_empty() { send_key(53, 0, Some(app.pid)); }
                            return Err(format!("選單找不到 '{}'", seg));
                        };
                        if is_leaf {
                            check_element_safety(cmd, app_name, "AXMenuItem", &hit_title, "", &policy);
                        }
                        let mut sub = if !is_leaf { ax_children(chosen, "AXChildren") } else { Vec::new() };
                        if is_leaf || sub.is_empty() {
                            let err = ax_press(chosen);
                            if err != K_AX_ERROR_SUCCESS {
                                for s in sub { CFRelease(s); }
                                CFRelease(chosen);
                                CFRelease(container);
                                if !traversed.is_empty() { send_key(53, 0, Some(app.pid)); }
                                return Err(format!("選單 AXPress '{}' 失敗 (code={})", hit_title, err));
                            }
                            traversed.push(hit_title);
                            if !is_leaf {
                                thread::sleep(Duration::from_millis(120));
                                sub = ax_children(chosen, "AXChildren");
                            }
                        } else {
                            traversed.push(hit_title);
                        }
                        CFRelease(chosen);
                        CFRelease(container);
                        if let Some(&first_sub) = sub.first() {
                            CFRetain(first_sub);
                            container = first_sub;
                        } else {
                            container = ptr::null();
                        }
                        for s in sub { CFRelease(s); }
                        if !is_leaf && container.is_null() {
                            if !traversed.is_empty() { send_key(53, 0, Some(app.pid)); }
                            return Err(format!("選單展開 '{}' 後無子選單", seg));
                        }
                        if container.is_null() {
                            break;
                        }
                    }
                    if !container.is_null() { CFRelease(container); }
                    Ok(traversed)
                };

                let mut res = run_menu();
                let mut guard_opt: Option<FocusGuard> = None;
                if res.is_err() && fmode == FocusMode::Fallback {
                    if let Some(ec) = prepare_focus_steal(&app, ax_app, false) {
                        process::exit(ec as i32);
                    }
                    guard_opt = Some(FocusGuard::new());
                    did_steal = true;
                    res = run_menu();
                }

                let restored = if let Some(g) = guard_opt { g.finish() } else { false };
                match res {
                    Ok(trav) => {
                        let t_json: Vec<String> = trav.iter().map(|s| json_escape(s)).collect();
                        let method = if did_steal { "axmenu_restore" } else { "axmenu_nofocus" };
                        append_audit_log(&policy, cmd, Some(app_name), method, restored, "allowed", 0);
                        println!(
                            "{{\"ok\":true,\"traversed\":[{}],\"method\":{},\"focusRestored\":{}}}",
                            t_json.join(","),
                            json_escape(method),
                            restored
                        );
                    }
                    Err(e) => {
                        append_audit_log(&policy, cmd, Some(app_name), if did_steal { "axmenu_restore" } else { "axmenu_nofocus" }, restored, "error", ExitCode::NotFound as i32);
                        eprintln!("ERROR: {}", e);
                        process::exit(ExitCode::NotFound as i32);
                    }
                }
            }

            "scroll" => {
                let Some(app_name) = flag_val(&args, "--app") else {
                    eprintln!("ERROR: --app 必填");
                    process::exit(ExitCode::Error as i32);
                };
                let Some(app) = find_app(app_name) else {
                    eprintln!("ERROR: 找不到運行中的目標 App '{}'", app_name);
                    process::exit(ExitCode::Error as i32);
                };
                enforce_capability_and_bundle(cmd, Some(&app), &policy);
                let fmode = resolve_focus_mode(&args);
                let dy = flag_val(&args, "--dy").and_then(|s| s.parse::<i32>().ok()).unwrap_or(-8);
                let dx = flag_val(&args, "--dx").and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
                let repeat = flag_val(&args, "--repeat").and_then(|s| s.parse::<usize>().ok()).unwrap_or(1).clamp(1, 50);

                let (sx, sy) = if let (Some(nxs), Some(nys)) = (flag_val(&args, "--nx"), flag_val(&args, "--ny")) {
                    let (Ok(nx), Ok(ny)) = (nxs.parse::<f64>(), nys.parse::<f64>()) else {
                        eprintln!("ERROR: --nx/--ny 需為數字 (0..1000)");
                        process::exit(ExitCode::Error as i32);
                    };
                    let Some(w) = visible_main_windows(app_name).into_iter().next().or_else(|| {
                        list_visible_windows(Some(app_name), false).into_iter().find(|w| w.layer == 0 && w.width >= 100.0 && w.height >= 100.0)
                    }) else {
                        eprintln!("ERROR: 找不到 '{}' 可見視窗以換算 --nx/--ny", app_name);
                        process::exit(ExitCode::NotFound as i32);
                    };
                    (w.x + (nx.clamp(0.0, 1000.0) / 1000.0) * w.width, w.y + (ny.clamp(0.0, 1000.0) / 1000.0) * w.height)
                } else if let (Some(xs), Some(ys)) = (flag_val(&args, "--x"), flag_val(&args, "--y")) {
                    let (Ok(x), Ok(y)) = (xs.parse::<f64>(), ys.parse::<f64>()) else {
                        eprintln!("ERROR: 無效的 --x/--y 座標");
                        process::exit(ExitCode::Error as i32);
                    };
                    (x, y)
                } else if flag_val(&args, "--x").is_some() || flag_val(&args, "--y").is_some() {
                    eprintln!("ERROR: --x 與 --y 必須同時提供");
                    process::exit(ExitCode::Error as i32);
                } else if let Some(w) = visible_main_windows(app_name).into_iter().next().or_else(|| {
                    list_visible_windows(Some(app_name), false).into_iter().find(|w| w.layer == 0 && w.width >= 100.0 && w.height >= 100.0)
                }) {
                    (w.x + w.width * 0.5, w.y + w.height * 0.5)
                } else {
                    eprintln!("ERROR: 找不到 '{}' 可見視窗座標", app_name);
                    process::exit(ExitCode::NotFound as i32);
                };

                if fmode == FocusMode::Never {
                    let ok = post_scroll(Some(app.pid), sx, sy, dy, dx, repeat);
                    let ps = collect_post_state_json(Some(app_name));
                    append_audit_log(&policy, cmd, Some(app_name), "postToPid_scroll", false, "allowed", if ok { 0 } else { ExitCode::FocusFailed as i32 });
                    println!(
                        "{{\"ok\":{},\"method\":\"postToPid_scroll\",\"x\":{},\"y\":{},\"dy\":{},\"dx\":{},\"repeat\":{},\"focusRestored\":false,\"postState\":{}}}",
                        ok, sx, sy, dy, dx, repeat, ps
                    );
                    CFRelease(app.obj);
                    process::exit(if ok { ExitCode::Ok as i32 } else { ExitCode::FocusFailed as i32 });
                }

                let ax_app = AXUIElementCreateApplication(app.pid);
                if let Some(ec) = prepare_focus_steal(&app, ax_app, true) {
                    process::exit(ec as i32);
                }
                let guard = FocusGuard::new();
                if let Some(hpid) = hit_test_top_pid(sx, sy) {
                    if hpid != app.pid {
                        let _ = guard.finish();
                        eprintln!("ERROR: 座標 ({},{}) 最上層視窗屬於 PID={} 而非目標 PID={}", sx, sy, hpid, app.pid);
                        process::exit(ExitCode::FocusFailed as i32);
                    }
                }
                let ok = post_scroll(None, sx, sy, dy, dx, repeat);
                let restored = guard.finish();
                CFRelease(ax_app);
                CFRelease(app.obj);
                let ps = collect_post_state_json(Some(app_name));
                append_audit_log(&policy, cmd, Some(app_name), "scroll_restore", restored, "allowed", if ok { 0 } else { ExitCode::FocusFailed as i32 });
                println!(
                    "{{\"ok\":{},\"method\":\"scroll_restore\",\"x\":{},\"y\":{},\"dy\":{},\"dx\":{},\"repeat\":{},\"focusRestored\":{},\"postState\":{}}}",
                    ok, sx, sy, dy, dx, repeat, restored, ps
                );
                process::exit(if ok { ExitCode::Ok as i32 } else { ExitCode::FocusFailed as i32 });
            }

            "wait" => {
                let appear_t = flag_val(&args, "--appear");
                let disappear_t = flag_val(&args, "--disappear");
                let Some(app_name) = flag_val(&args, "--app") else {
                    eprintln!("ERROR: --app 必填");
                    process::exit(ExitCode::Error as i32);
                };
                if appear_t.is_none() && disappear_t.is_none() {
                    eprintln!("ERROR: 需要 --appear 或 --disappear");
                    process::exit(ExitCode::Error as i32);
                }
                let Some(app) = find_app(app_name) else {
                    eprintln!("ERROR: 找不到目標 App '{}'", app_name);
                    process::exit(ExitCode::Error as i32);
                };
                let auto_press: Vec<String> = flag_val(&args, "--auto-press")
                    .unwrap_or("")
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                enforce_capability_and_bundle_ex(cmd, Some(&app), &policy, !auto_press.is_empty());
                let ax_app = AXUIElementCreateApplication(app.pid);
                enable_web_accessibility(ax_app);

                let scope = flag_val(&args, "--scope").unwrap_or("window");
                let role_str = flag_val(&args, "--role").unwrap_or("AXButton,AXStaticText,AXLink,AXTextField,AXTextArea");
                let roles: HashSet<String> = role_str.split(',').map(|s| s.trim().to_string()).collect();
                let timeout_sec = flag_val(&args, "--timeout").and_then(|s| s.parse::<f64>().ok()).unwrap_or(45.0);
                let interval_sec = flag_val(&args, "--interval").and_then(|s| s.parse::<f64>().ok()).unwrap_or(2.0).max(0.5);
                let tail_n = flag_val(&args, "--tail").and_then(|s| s.parse::<usize>().ok()).unwrap_or(25);

                let deadline = Instant::now() + Duration::from_secs_f64(timeout_sec);
                let mut auto_pressed: Vec<String> = Vec::new();
                let mut met = false;
                let mut last_items: Vec<AXItem>;

                loop {
                    let mut found = Vec::new();
                    for root in collect_roots(ax_app, scope) {
                        walk_ax(root, 0, 38, Some(&roles), None, 0.0, false, &mut found);
                        CFRelease(root);
                    }
                    if !auto_press.is_empty() {
                        for &(el, ref it) in &found {
                            if it.role == "AXButton" && auto_press.iter().any(|p| *p == it.title || *p == it.desc) {
                                check_element_safety(cmd, app_name, &it.role, &it.title, &it.desc, &policy);
                                if ax_press(el) == K_AX_ERROR_SUCCESS {
                                    let pressed = if !it.title.is_empty() { it.title.clone() } else { it.desc.clone() };
                                    append_audit_log(&policy, cmd, Some(app_name), "wait_auto_press", false, "allowed", 0);
                                    auto_pressed.push(pressed);
                                    thread::sleep(Duration::from_millis(400));
                                }
                            }
                        }
                    }
                    last_items = found.iter().map(|(_, it)| it.clone()).collect();
                    free_ax_matches(found);

                    let appear_ok = appear_t
                        .map(|t| last_items.iter().any(|it| match_field(it, t, true)))
                        .unwrap_or(true);
                    let disappear_ok = disappear_t
                        .map(|t| !last_items.is_empty() && !last_items.iter().any(|it| match_field(it, t, true)))
                        .unwrap_or(true);
                    if appear_ok && disappear_ok {
                        met = true;
                        break;
                    }
                    if Instant::now() >= deadline {
                        break;
                    }
                    thread::sleep(Duration::from_secs_f64(interval_sec));
                }

                let mut shot_path = String::new();
                if let Some(cap_out) = flag_val(&args, "--capture-out") {
                    let wins = visible_main_windows(app_name);
                    let (ok, _) = capture_image(wins.first(), false, wins.is_empty(), cap_out);
                    if ok {
                        shot_path = cap_out.to_string();
                    }
                }

                let tail_vec: Vec<String> = last_items
                    .iter()
                    .filter_map(|it| {
                        let s = if !it.value.is_empty() { &it.value } else { &it.title };
                        if s.is_empty() { None } else { Some(format!("{}: {}", it.role, s)) }
                    })
                    .collect();
                let start = tail_vec.len().saturating_sub(tail_n);
                let tail_slice = &tail_vec[start..];

                if as_json {
                    let ap_json: Vec<String> = auto_pressed.iter().map(|s| json_escape(s)).collect();
                    let tl_json: Vec<String> = tail_slice.iter().map(|s| json_escape(s)).collect();
                    println!(
                        "{{\"ok\":{},\"autoPressed\":[{}],\"screenshot\":{},\"tail\":[{}]}}",
                        met,
                        ap_json.join(","),
                        json_escape(&shot_path),
                        tl_json.join(",")
                    );
                } else {
                    println!("WAIT ok={} autoPressed={:?}", met, auto_pressed);
                    for l in tail_slice {
                        println!("{}", l);
                    }
                }
                process::exit(if met { ExitCode::Ok as i32 } else { ExitCode::CaptureOrPerm as i32 });
            }

            "capture" => {
                let Some(app_name) = flag_val(&args, "--app") else {
                    eprintln!("ERROR: 需要 --app <AppName>");
                    process::exit(ExitCode::Error as i32);
                };
                if let Some(app) = find_app(app_name) {
                    enforce_capability_and_bundle(cmd, Some(&app), &policy);
                    CFRelease(app.obj);
                }
                let full_mode = has_flag(&args, "--full");
                let bounds_mode = has_flag(&args, "--bounds");
                if full_mode || bounds_mode {
                    enforce_screen_no_denied_bundles(cmd, &policy);
                }

                let mut wins = visible_main_windows(app_name);
                if wins.is_empty() && !bounds_mode && !full_mode {
                    wins = list_visible_windows(Some(app_name), false)
                        .into_iter()
                        .filter(|w| w.layer == 0 && w.width >= 100.0 && w.height >= 100.0 && !w.title.is_empty())
                        .collect();
                }
                if !full_mode && wins.is_empty() {
                    eprintln!("ERROR: 找不到符合 '{}' 的可見主視窗", app_name);
                    process::exit(ExitCode::NotFound as i32);
                }
                let win = wins.first();
                if let Some(w) = win {
                    let wbid = bundle_id_for_pid(w.pid);
                    if !wbid.is_empty() && policy.deny_bundles.iter().any(|p| bundle_pattern_matches(&wbid, p)) {
                        println!("{{\"ok\":false,\"safetyDecision\":\"blocked\",\"reason\":\"sensitive_bundle_blocked\",\"bundleId\":{}}}", json_escape(&wbid));
                        append_audit_log(&policy, cmd, Some(&w.owner), "bundle_blocked", false, "blocked", ExitCode::PolicyBlocked as i32);
                        process::exit(ExitCode::PolicyBlocked as i32);
                    }
                }
                let out_path = if let Some(p) = flag_val(&args, "--out") {
                    p.to_string()
                } else {
                    let default_dir = default_verify_dir();
                    if let Err(e) = fs::create_dir_all(&default_dir) {
                        eprintln!("ERROR: 無法建立截圖目錄 '{}': {}", default_dir, e);
                        process::exit(ExitCode::CaptureOrPerm as i32);
                    }
                    let safe_name = sanitize_filename_part(app_name);
                    let ts_ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
                    format!("{}/{}_{}_{}.png", default_dir, safe_name, ts_ms, process::id())
                };

                let (cap_ok, method) = capture_image(win, bounds_mode, full_mode, &out_path);
                if !cap_ok {
                    eprintln!("ERROR: 截圖失敗 ({})", method);
                    process::exit(ExitCode::CaptureOrPerm as i32);
                }

                let want_boxes = has_flag(&args, "--boxes");
                let want_ocr = has_flag(&args, "--ocr") || want_boxes;
                let frame = target_frame_for_capture(win, bounds_mode, full_mode);
                let (ocr_text, boxes) = if want_ocr {
                    recognize_ocr_boxes(&out_path, frame)
                } else {
                    (String::new(), Vec::new())
                };
                let wid = win.map(|w| w.window_id).unwrap_or(0);

                if as_json {
                    if want_boxes {
                        let b_json: Vec<String> = boxes.iter().map(|b| b.to_json()).collect();
                        println!(
                            "{{\"ok\":true,\"windowId\":{},\"path\":{},\"method\":{},\"ocr\":{},\"boxes\":[{}]}}",
                            wid,
                            json_escape(&out_path),
                            json_escape(method),
                            json_escape(&ocr_text),
                            b_json.join(",")
                        );
                    } else {
                        println!(
                            "{{\"ok\":true,\"windowId\":{},\"path\":{},\"method\":{},\"ocr\":{}}}",
                            wid,
                            json_escape(&out_path),
                            json_escape(method),
                            json_escape(&ocr_text)
                        );
                    }
                } else {
                    println!("CAPTURED: {} (windowId={}, method={}, focusRestored=false)", out_path, wid, method);
                    if !ocr_text.is_empty() {
                        println!("--- MACOS_OCR ---");
                        println!("{}", ocr_text.trim());
                    }
                    if want_boxes && !boxes.is_empty() {
                        println!("--- OCR_BOXES ({}) ---", boxes.len());
                        for b in boxes {
                            println!("[{},{},{},{}] mid=({},{}) {}", b.x, b.y, b.width, b.height, b.mid_x as i32, b.mid_y as i32, b.text);
                        }
                    }
                }
            }

            _ => {
                eprintln!("ERROR: 未知子命令 '{}'", cmd);
                print_usage();
                process::exit(ExitCode::Error as i32);
            }
        }
    }
}
