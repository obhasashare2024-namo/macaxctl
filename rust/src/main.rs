#![allow(non_camel_case_types, non_snake_case, dead_code)]

mod json;
mod mcp;
mod som;

use std::collections::{HashMap, HashSet};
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
    fn AXUIElementIsAttributeSettable(element: AXUIElementRef, attribute: CFStringRef, settable: *mut Boolean) -> AXError;
    fn AXUIElementPerformAction(element: AXUIElementRef, action: CFStringRef) -> AXError;
    fn AXUIElementCopyActionNames(element: AXUIElementRef, names: *mut CFArrayRef) -> AXError;
    fn getuid() -> u32;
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
    StaleElement = 16,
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
    ax_perform(el, "AXPress")
}

unsafe fn ax_perform(el: AXUIElementRef, action: &str) -> AXError {
    let act = cfstr(action);
    let err = AXUIElementPerformAction(el, act);
    CFRelease(act);
    err
}

unsafe fn ax_action_names(el: AXUIElementRef) -> Vec<String> {
    let mut arr: CFArrayRef = ptr::null();
    if AXUIElementCopyActionNames(el, &mut arr) != K_AX_ERROR_SUCCESS || arr.is_null() {
        return Vec::new();
    }
    let count = CFArrayGetCount(arr);
    let mut out = Vec::with_capacity(count.max(0) as usize);
    for i in 0..count {
        let item = CFArrayGetValueAtIndex(arr, i) as CFStringRef;
        if !item.is_null() {
            if let Some(s) = from_cfstr(item) {
                if !s.is_empty() {
                    out.push(s);
                }
            }
        }
    }
    CFRelease(arr);
    out
}

unsafe fn ax_is_settable(el: AXUIElementRef, attr: &str) -> bool {
    let k = cfstr(attr);
    let mut settable: Boolean = 0;
    let err = AXUIElementIsAttributeSettable(el, k, &mut settable);
    CFRelease(k);
    err == K_AX_ERROR_SUCCESS && settable != 0
}

unsafe fn ax_set_str(el: AXUIElementRef, attr: &str, val: &str) -> AXError {
    let k = cfstr(attr);
    let v = cfstr(val);
    let err = AXUIElementSetAttributeValue(el, k, v);
    CFRelease(v);
    CFRelease(k);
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
    index: usize,
    path: String,
    depth: usize,
    role: String,
    identifier: String,
    title: String,
    desc: String,
    value: String,
    enabled: bool,
    focused: bool,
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
            "{{\"index\":{},\"path\":{},\"depth\":{},\"role\":{},\"identifier\":{},\"title\":{},\"desc\":{},\"value\":{},\"enabled\":{},\"focused\":{},\"x\":{},\"y\":{},\"width\":{},\"height\":{},\"midX\":{},\"midY\":{}}}",
            self.index,
            json_escape(&self.path),
            self.depth,
            json_escape(&self.role),
            json_escape(&self.identifier),
            json_escape(&self.title),
            json_escape(&self.desc),
            json_escape(&self.value),
            self.enabled,
            self.focused,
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

unsafe fn find_window_by_id(app_name: Option<&str>, wid: i32) -> Option<WinInfo> {
    list_visible_windows(app_name, true)
        .into_iter()
        .find(|w| w.window_id == wid)
        .or_else(|| {
            list_visible_windows(None, true)
                .into_iter()
                .find(|w| w.window_id == wid)
        })
}

fn parse_window_id(args: &[String]) -> Option<i32> {
    flag_val(args, "--window-id").and_then(|s| s.parse::<i32>().ok())
}

unsafe fn resolve_target_window(app_name: &str, args: &[String]) -> Option<WinInfo> {
    if let Some(wid) = parse_window_id(args) {
        let found = find_window_by_id(Some(app_name), wid);
        if found.is_none() {
            eprintln!("ERROR: 找不到 windowId={} 對應的可見視窗", wid);
            process::exit(ExitCode::NotFound as i32);
        }
        return found;
    }
    None
}

unsafe fn collect_roots_for_window(ax_app: AXUIElementRef, scope: &str, target_win: Option<&WinInfo>) -> Vec<AXUIElementRef> {
    let Some(tw) = target_win else {
        return collect_roots(ax_app, scope);
    };
    let mut matched = Vec::new();
    let mut seen: Vec<AXUIElementRef> = Vec::new();
    let mut candidates = ax_children(ax_app, "AXWindows");
    if let Some(fw) = ax_attr(ax_app, "AXFocusedWindow") {
        candidates.push(fw);
    }
    for w in candidates {
        let mut is_dup = false;
        for &s in &seen {
            if CFEqual(w, s) != 0 {
                is_dup = true;
                break;
            }
        }
        if is_dup {
            CFRelease(w);
            continue;
        }
        let r = ax_rect(w);
        let rect_match = r.size.width > 0.0
            && (r.origin.x - tw.x).abs() <= 8.0
            && (r.origin.y - tw.y).abs() <= 8.0
            && (r.size.width - tw.width).abs() <= 8.0
            && (r.size.height - tw.height).abs() <= 8.0;
        let title_match = !tw.title.is_empty() && ax_str(w, "AXTitle") == tw.title;
        if rect_match || title_match {
            seen.push(w);
            matched.push(w);
        } else {
            CFRelease(w);
        }
    }
    if matched.is_empty() {
        collect_roots(ax_app, scope)
    } else {
        matched
    }
}

const MAX_AX_NODES: usize = 5000;

unsafe fn walk_ax_inner(
    el: AXUIElementRef,
    path: &str,
    depth: usize,
    max_depth: usize,
    roles: Option<&HashSet<String>>,
    query_lower: Option<&str>,
    min_y: f64,
    require_rect: bool,
    visited: &mut usize,
    seq_idx: &mut usize,
    out: &mut Vec<(AXUIElementRef, AXItem)>,
) {
    if depth > max_depth || *visited >= MAX_AX_NODES {
        return;
    }
    *visited += 1;
    let role = ax_str(el, "AXRole");
    let identifier = ax_str(el, "AXIdentifier");
    let title = ax_str(el, "AXTitle");
    let desc = ax_str(el, "AXDescription");
    let val = ax_str(el, "AXValue");
    let combined = format!("{} {} {} {}", title, desc, val, identifier).trim().to_string();

    let role_ok = roles.map(|rs| rs.contains(&role)).unwrap_or(true);
    if role_ok && !combined.is_empty() {
        let r = ax_rect(el);
        let has_geom = r.size.width > 0.0 && r.size.height > 0.0;
        let pass_geom = !require_rect || (r.origin.y >= min_y && has_geom);
        if pass_geom {
            *seq_idx += 1;
            let cur_idx = *seq_idx;
            let match_q = query_lower
                .map(|ql| combined.to_lowercase().contains(ql))
                .unwrap_or(true);
            if match_q {
                let enabled = ax_bool(el, "AXEnabled").unwrap_or(true);
                let focused = ax_bool(el, "AXFocused").unwrap_or(false);
                CFRetain(el);
                let val_trunc: String = val.chars().take(240).collect();
                out.push((
                    el,
                    AXItem {
                        index: cur_idx,
                        path: path.to_string(),
                        depth,
                        role,
                        identifier,
                        title,
                        desc,
                        value: val_trunc,
                        enabled,
                        focused,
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

    for (ci, child) in ax_children(el, "AXChildren").into_iter().enumerate() {
        if *visited < MAX_AX_NODES {
            let cpath = if path.is_empty() { ci.to_string() } else { format!("{}/{}", path, ci) };
            walk_ax_inner(child, &cpath, depth + 1, max_depth, roles, query_lower, min_y, require_rect, visited, seq_idx, out);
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
    walk_ax_with_root(el, "0", depth, max_depth, roles, query, min_y, require_rect, &mut 0usize, out);
}

unsafe fn walk_ax_with_root(
    el: AXUIElementRef,
    root_prefix: &str,
    depth: usize,
    max_depth: usize,
    roles: Option<&HashSet<String>>,
    query: Option<&str>,
    min_y: f64,
    require_rect: bool,
    seq_idx: &mut usize,
    out: &mut Vec<(AXUIElementRef, AXItem)>,
) {
    let ql = query.map(|q| q.to_lowercase());
    let mut visited = 0usize;
    walk_ax_inner(el, root_prefix, depth, max_depth, roles, ql.as_deref(), min_y, require_rect, &mut visited, seq_idx, out);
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

fn parse_rect_arg(s: &str) -> Option<CGRect> {
    let raw: Vec<&str> = s.split(',').collect();
    if raw.len() != 4 {
        return None;
    }
    let mut parts = [0.0f64; 4];
    for (i, tok) in raw.iter().enumerate() {
        let v = tok.trim().parse::<f64>().ok()?;
        if !v.is_finite() {
            return None;
        }
        parts[i] = v;
    }
    if !(parts[2] > 0.0 && parts[3] > 0.0) {
        return None;
    }
    Some(CGRect {
        origin: CGPoint { x: parts[0], y: parts[1] },
        size: CGSize { width: parts[2], height: parts[3] },
    })
}

fn fnv1a_bytes(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn fnv1a_str(s: &str) -> u64 {
    fnv1a_bytes(s.as_bytes())
}

fn fnv1a_file_hash(path: &str) -> Option<u64> {
    let bytes = fs::read(path).ok()?;
    Some(fnv1a_bytes(&bytes))
}

fn sanitize_tsv_cell(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ")
}

fn snap_file_path(pid: i32, wid: i32) -> String {
    let uid = unsafe { getuid() };
    format!("/tmp/macaxctl-snap-{}-{}-{}.tsv", uid, pid, wid)
}

fn diff_cache_path(pid: i32, wid: i32) -> String {
    let uid = unsafe { getuid() };
    format!("/tmp/macaxctl-tree-{}-{}-{}.cache", uid, pid, wid)
}

fn atomic_write_0600(path: &str, content: &str) {
    let tmp = format!("{}.tmp.{}", path, process::id());
    if fs::write(&tmp, content.as_bytes()).is_ok() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
        }
        let _ = fs::rename(&tmp, path);
    }
}

fn save_tree_snapshot(pid: i32, wid: i32, items: &[AXItem]) {
    let now_epoch = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let mut out = format!("#ts={}\n", now_epoch);
    for it in items {
        let th = fnv1a_str(&it.title);
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{:016x}\t{}\t{}\t{}\t{}\n",
            it.index,
            sanitize_tsv_cell(&it.path),
            sanitize_tsv_cell(&it.role),
            sanitize_tsv_cell(&it.identifier),
            th,
            it.x,
            it.y,
            it.width,
            it.height
        ));
    }
    atomic_write_0600(&snap_file_path(pid, wid), &out);
}

#[derive(Clone)]
struct SnapEntry {
    index: usize,
    path: String,
    role: String,
    identifier: String,
    title_hash: u64,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

fn parse_tree_snapshot_str(raw: &str, now_secs: u64, max_age_secs: u64) -> Result<Vec<SnapEntry>, &'static str> {
    let mut lines = raw.lines();
    let header = lines.next().ok_or("snapshot_empty")?;
    let ts_s = header.strip_prefix("#ts=").ok_or("snapshot_invalid_header")?;
    let ts = ts_s.trim().parse::<u64>().map_err(|_| "snapshot_invalid_header")?;
    if ts == 0 || now_secs.saturating_sub(ts) > max_age_secs || ts.saturating_sub(now_secs) > max_age_secs {
        return Err("snapshot_expired");
    }
    let mut out = Vec::new();
    for line in lines {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 9 {
            continue;
        }
        let Ok(index) = cols[0].parse::<usize>() else { continue; };
        let title_hash = u64::from_str_radix(cols[4], 16).unwrap_or(0);
        out.push(SnapEntry {
            index,
            path: cols[1].to_string(),
            role: cols[2].to_string(),
            identifier: cols[3].to_string(),
            title_hash,
            x: cols[5].parse().unwrap_or(0),
            y: cols[6].parse().unwrap_or(0),
            w: cols[7].parse().unwrap_or(0),
            h: cols[8].parse().unwrap_or(0),
        });
    }
    Ok(out)
}

fn load_tree_snapshot(pid: i32, wid: i32, max_age_secs: u64) -> Result<Vec<SnapEntry>, &'static str> {
    let p = snap_file_path(pid, wid);
    let raw = fs::read_to_string(&p).map_err(|_| "snapshot_missing")?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    parse_tree_snapshot_str(&raw, now, max_age_secs)
}

unsafe fn navigate_by_ordinal_path(roots: &[AXUIElementRef], path: &str) -> Option<AXUIElementRef> {
    let mut parts = path.split('/').filter_map(|s| s.parse::<usize>().ok());
    let root_idx = parts.next()?;
    let &root = roots.get(root_idx)?;
    CFRetain(root);
    let mut cur = root;
    for child_idx in parts {
        let children = ax_children(cur, "AXChildren");
        if child_idx >= children.len() {
            for c in children {
                CFRelease(c);
            }
            CFRelease(cur);
            return None;
        }
        let next = children[child_idx];
        CFRetain(next);
        for c in children {
            CFRelease(c);
        }
        CFRelease(cur);
        cur = next;
    }
    Some(cur)
}

unsafe fn ax_item_from_ref(el: AXUIElementRef, index: usize, path: &str) -> AXItem {
    let role = ax_str(el, "AXRole");
    let identifier = ax_str(el, "AXIdentifier");
    let title = ax_str(el, "AXTitle");
    let desc = ax_str(el, "AXDescription");
    let val = ax_str(el, "AXValue").chars().take(240).collect();
    let enabled = ax_bool(el, "AXEnabled").unwrap_or(true);
    let focused = ax_bool(el, "AXFocused").unwrap_or(false);
    let r = ax_rect(el);
    AXItem {
        index,
        path: path.to_string(),
        depth: path.split('/').count().saturating_sub(1),
        role,
        identifier,
        title,
        desc,
        value: val,
        enabled,
        focused,
        x: r.origin.x as i32,
        y: r.origin.y as i32,
        width: r.size.width as i32,
        height: r.size.height as i32,
        mid_x: r.mid_x(),
        mid_y: r.mid_y(),
    }
}

unsafe fn resolve_element_by_index(
    ax_app: AXUIElementRef,
    scope: &str,
    target_win: Option<&WinInfo>,
    pid: i32,
    wid: i32,
    elem_idx: usize,
) -> Result<(AXUIElementRef, AXItem), &'static str> {
    let entries = load_tree_snapshot(pid, wid, 30)?;
    let entry = entries.into_iter().find(|e| e.index == elem_idx).ok_or("index_not_in_snapshot")?;
    let roots = collect_roots_for_window(ax_app, scope, target_win);
    let el_opt = navigate_by_ordinal_path(&roots, &entry.path);
    for r in roots {
        CFRelease(r);
    }
    let el = el_opt.ok_or("stale_path_unreachable")?;
    let item = ax_item_from_ref(el, entry.index, &entry.path);
    let th = fnv1a_str(&item.title);
    let dx = (item.x - entry.x).abs();
    let dy = (item.y - entry.y).abs();
    if item.role != entry.role
        || (!entry.identifier.is_empty() && item.identifier != entry.identifier)
        || (entry.identifier.is_empty() && th != entry.title_hash)
        || dx > 48
        || dy > 48
    {
        CFRelease(el);
        return Err("stale_element_mismatch");
    }
    Ok((el, item))
}

fn item_hashes(it: &AXItem, concealed: bool) -> (u64, u64) {
    let id_h = fnv1a_str(&format!("{}|{}|{}|{}", it.path, it.role, it.identifier, it.title));
    let safe_val = if concealed || it.role == "AXSecureTextField" {
        "<redacted>".to_string()
    } else {
        it.value.clone()
    };
    let rx = it.x / 4;
    let ry = it.y / 4;
    let st_h = fnv1a_str(&format!("{}|{}|{}|{},{}", safe_val, it.enabled, it.focused, rx, ry));
    (id_h, st_h)
}

fn compute_and_save_tree_diff(pid: i32, wid: i32, items: &[AXItem], concealed: bool) -> String {
    let cpath = diff_cache_path(pid, wid);
    let mut prev_map: HashMap<u64, (usize, u64)> = HashMap::new();
    let mut has_prev = false;
    if let Ok(raw) = fs::read_to_string(&cpath) {
        for line in raw.lines() {
            let cols: Vec<&str> = line.split('\t').collect();
            if cols.len() >= 3 {
                if let (Ok(idx), Ok(ih), Ok(sh)) = (
                    cols[0].parse::<usize>(),
                    u64::from_str_radix(cols[1], 16),
                    u64::from_str_radix(cols[2], 16),
                ) {
                    prev_map.insert(ih, (idx, sh));
                    has_prev = true;
                }
            }
        }
    }

    let mut next_cache = String::new();
    let mut cur_ids: HashSet<u64> = HashSet::with_capacity(items.len());
    let mut added: Vec<String> = Vec::new();
    let mut modified: Vec<String> = Vec::new();
    for it in items {
        let (ih, sh) = item_hashes(it, concealed);
        cur_ids.insert(ih);
        next_cache.push_str(&format!("{}\t{:016x}\t{:016x}\n", it.index, ih, sh));
        if has_prev {
            match prev_map.get(&ih) {
                None => added.push(it.to_json()),
                Some(&(_, old_sh)) if old_sh != sh => modified.push(it.to_json()),
                _ => {}
            }
        }
    }
    atomic_write_0600(&cpath, &next_cache);

    if !has_prev {
        let arr: Vec<String> = items.iter().map(|it| it.to_json()).collect();
        return format!("{{\"treeDiff\":false,\"changed\":true,\"count\":{},\"items\":[{}]}}", items.len(), arr.join(","));
    }

    let mut removed_idxs: Vec<usize> = prev_map
        .iter()
        .filter(|(ih, _)| !cur_ids.contains(ih))
        .map(|(_, (idx, _))| *idx)
        .collect();
    removed_idxs.sort_unstable();
    let mut removed_ranges: Vec<String> = Vec::new();
    let mut ri = 0;
    while ri < removed_idxs.len() {
        let start = removed_idxs[ri];
        let mut end = start;
        while ri + 1 < removed_idxs.len() && removed_idxs[ri + 1] == end + 1 {
            ri += 1;
            end = removed_idxs[ri];
        }
        if start == end {
            removed_ranges.push(json_escape(&format!("{}", start)));
        } else {
            removed_ranges.push(json_escape(&format!("{}..{}", start, end)));
        }
        ri += 1;
    }

    let changed = !added.is_empty() || !modified.is_empty() || !removed_ranges.is_empty();
    let summary = if changed { "Accessibility tree updated" } else { "No change in the accessibility tree" };
    format!(
        "{{\"treeDiff\":true,\"changed\":{},\"summary\":{},\"added\":[{}],\"modified\":[{}],\"removed\":[{}]}}",
        changed,
        json_escape(summary),
        added.join(","),
        modified.join(","),
        removed_ranges.join(",")
    )
}

unsafe fn resolve_region_rect(base: CGRect, win: Option<&WinInfo>, region: CGRect) -> CGRect {
    let abs = if let Some(w) = win {
        if region.origin.x >= w.x && region.origin.y >= w.y
            && region.origin.x < w.x + w.width && region.origin.y < w.y + w.height
        {
            region
        } else {
            CGRect {
                origin: CGPoint { x: w.x + region.origin.x, y: w.y + region.origin.y },
                size: region.size,
            }
        }
    } else {
        region
    };
    let x0 = abs.origin.x.max(base.origin.x);
    let y0 = abs.origin.y.max(base.origin.y);
    let x1 = (abs.origin.x + abs.size.width).min(base.origin.x + base.size.width);
    let y1 = (abs.origin.y + abs.size.height).min(base.origin.y + base.size.height);
    CGRect {
        origin: CGPoint { x: x0, y: y0 },
        size: CGSize { width: (x1 - x0).max(1.0), height: (y1 - y0).max(1.0) },
    }
}

unsafe fn capture_region_image(
    win: Option<&WinInfo>,
    region: Option<CGRect>,
    bounds_mode: bool,
    full_mode: bool,
    out_path: &str,
) -> (bool, &'static str, CGRect) {
    let base = target_frame_for_capture(win, bounds_mode, full_mode);
    if let Some(reg) = region {
        if CGPreflightScreenCaptureAccess() == 0 {
            return (false, "no_screen_recording_permission", base);
        }
        let crop = resolve_region_rect(base, win, reg);
        let rect_arg = format!(
            "{},{},{},{}",
            crop.origin.x.round() as i32,
            crop.origin.y.round() as i32,
            crop.size.width.round() as i32,
            crop.size.height.round() as i32
        );
        match Command::new("/usr/sbin/screencapture").args(["-x", "-R", &rect_arg, out_path]).status() {
            Ok(st) if st.success() => {
                let _ = fs::set_permissions(out_path, fs::Permissions::from_mode(0o600));
                return (true, "screencapture_region", crop);
            }
            _ => return (false, "screencapture_failed", crop),
        }
    }
    let (ok, method) = capture_image(win, bounds_mode, full_mode, out_path);
    (ok, method, base)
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

fn flag_vals<'a>(args: &'a [String], flag: &str) -> Vec<&'a str> {
    let eq_prefix = format!("{}=", flag);
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if let Some(val) = a.strip_prefix(&eq_prefix) {
            out.push(val);
            i += 1;
        } else if a == flag {
            if let Some(next) = args.get(i + 1) {
                out.push(next.as_str());
                i += 2;
            } else {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    out
}

fn flag_val<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    flag_vals(args, flag).into_iter().next()
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn detect_banned_focus_flag(args: &[String]) -> Option<&'static str> {
    if has_flag(args, "--force-focus") {
        Some("--force-focus")
    } else if has_flag(args, "--no-restore-focus") {
        Some("--no-restore-focus")
    } else if has_flag(args, "--activate") {
        Some("--activate")
    } else if flag_vals(args, "--focus").iter().any(|v| v.trim().eq_ignore_ascii_case("always")) {
        Some("--focus always")
    } else if flag_vals(args, "--mode").iter().any(|v| v.trim().eq_ignore_ascii_case("cgevent")) {
        Some("--mode cgevent")
    } else {
        None
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum FocusMode {
    Never,
    Fallback,
}

fn resolve_focus_mode(args: &[String]) -> FocusMode {
    if has_flag(args, "--no-activate") {
        return FocusMode::Never;
    }
    if let Some(f) = flag_val(args, "--focus") {
        return match f.trim().to_lowercase().as_str() {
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
    concealed: bool,
    intent: Option<String>,
    audit_log: Option<String>,
}

fn parse_policy_config(args: &[String]) -> PolicyConfig {
    let mut deny_actions: HashSet<String> = HashSet::new();
    for v in flag_vals(args, "--deny-actions") {
        for item in v.split(',') {
            let t = item.trim().to_lowercase();
            if !t.is_empty() { deny_actions.insert(t); }
        }
    }
    let mut allow_bundles: HashSet<String> = HashSet::new();
    for v in flag_vals(args, "--allow-bundle") {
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
    for v in flag_vals(args, "--deny-bundle") {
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
        concealed: has_flag(args, "--concealed"),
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
    let safe_intent = if cfg.concealed || safety_decision == "acknowledged_sensitive" {
        "[REDACTED_CONCEALED]"
    } else {
        cfg.intent.as_deref().unwrap_or("")
    };
    let line = format!(
        "{{\"ts\":{},\"cmd\":{},\"app\":{},\"intent\":{},\"method\":{},\"focusRestored\":{},\"safetyDecision\":{},\"exitCode\":{}}}\n",
        ts,
        json_escape(cmd),
        json_escape(app_name.unwrap_or("")),
        json_escape(safe_intent),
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
    let b = bid.trim().to_lowercase();
    let p = pat.trim().to_lowercase();
    if p.is_empty() || b.is_empty() || p.trim_matches('.').is_empty() {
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
    let mutating = force_mutating || matches!(cmd, "click" | "key" | "paste" | "menu" | "scroll" | "set-value" | "action" | "launch-app");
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
  macaxctl tree    --app <AppName> [--window-id <wid>] [--element-index <n>] [--max-elements <n>] [--diff] [--full-tree] [--role ...] [--query <text>] [--min-y <px>] [--max-depth <n>] [--scope window|all|menubar] [--json]
  macaxctl click   (--app <AppName> [--window-id <wid>] (--element-index <n> | --title <text> | --ocr-text <text> | --near-text <anchor> [--dx N] [--dy N]) [--within-box x,y,w,h] [--region x,y,w,h] [--focus never|fallback] [--allow-focus-fallback] ... | --app <AppName> --nx <0..1000> --ny <0..1000> | --app <AppName> --x <x> --y <y>) [--intent <str>] [--safety-guard] [--safety-ack <token>] [--audit-log <path>] [--json]
  macaxctl set-value --app <AppName> [--window-id <wid>] (--element-index <n> | --title <text> [--contains]) (--value <str> | --stdin) [--concealed] [--intent <str>] [--safety-guard] [--safety-ack <token>] [--json]
  macaxctl action  --app <AppName> [--window-id <wid>] (--element-index <n> | --title <text> [--contains]) (--action <AX...> | --list-actions) [--intent <str>] [--safety-guard] [--safety-ack <token>] [--json]
  macaxctl key     --app <AppName> --key <name> [--cmd] [--shift] [--opt] [--ctrl] [--focus never|fallback] [--allow-focus-fallback] [--intent <str>] [--json]
                   支援按鍵: a..z, 0..9, enter/return, tab, space, backspace/delete, esc, left/right/up/down, home, end, pageup, pagedown, comma(,), period(.), slash(/), minus(-), equal(=)
  macaxctl paste   --app <AppName> [--window-id <wid>] (--text <str> | --stdin) [--title <inputTitle> ...] [--submit] [--restore-clipboard] [--concealed] [--focus never|fallback] [--allow-focus-fallback] [--intent <str>] [--json]
  macaxctl menu    --app <AppName> --path \"選單>項目\" [--delimiter \">\"] [--focus never|fallback] [--allow-focus-fallback] [--intent <str>] [--json]
  macaxctl scroll  --app <AppName> [--window-id <wid>] [--dy <-8>] [--dx <0>] [--repeat <1>] [--x <x> --y <y> | --nx <0..1000> --ny <0..1000>] [--focus never|fallback] [--allow-focus-fallback] [--intent <str>] [--json]
  macaxctl wait    --app <AppName> [--window-id <wid>] (--appear <text> | --disappear <text> | --enabled <text> | --window-title <text> | --ocr-appear <text> | --ocr-disappear <text>) [--region x,y,w,h] [--role ...] [--scope window|all] [--contains] [--auto-press \"一律允許,允許\"] [--timeout 45] [--interval 2] [--tail 25] [--capture-out <pngPath>] [--json]
  macaxctl capture --app <AppName> [--window-id <wid>] [--region x,y,w,h] [--out <pngPath>] [--ocr] [--boxes] [--annotated[=hybrid|ax|ocr]] [--max-marks <60>] [--bounds | --full] [--json]
  macaxctl launch-app --app <AppName|BundleId> [--json]
  macaxctl schema  [--read-only] [--json]
  macaxctl mcp     [--read-only] [--allow-bundle <pat>] [--deny-bundle <pat>] [--audit-log <path>]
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
    if cmd == "schema" {
        let ro = has_flag(&args, "--read-only");
        println!("{}", mcp::tools_schema_json(ro));
        process::exit(ExitCode::Ok as i32);
    }
    if cmd == "mcp" {
        mcp::run_mcp_stdio(&args);
        process::exit(ExitCode::Ok as i32);
    }
    let no_auto_fallback = has_flag(&args, "--no-auto-fallback");
    let policy = parse_policy_config(&args);
    enforce_capability_and_bundle(cmd, None, &policy);

    if let Some(bad) = detect_banned_focus_flag(&args) {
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
    for f in flag_vals(&args, "--focus") {
        let low = f.trim().to_lowercase();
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
                let target_win = resolve_target_window(app_name, &args);
                let top_win = target_win.clone().or_else(|| visible_main_windows(app_name).into_iter().next());
                let wid = top_win.as_ref().map(|w| w.window_id).unwrap_or(0);
                let min_y = if target_win.is_some() && flag_val(&args, "--min-y").is_none() {
                    0.0
                } else {
                    default_min_y(flag_val(&args, "--min-y"), Some(&app), app_name, scope, top_win.as_ref().map(|w| w.y))
                };
                let max_depth = flag_val(&args, "--max-depth").and_then(|s| s.parse().ok()).unwrap_or(38usize).min(64);
                let max_elems = flag_val(&args, "--max-elements").and_then(|s| s.parse::<usize>().ok());
                let drill_idx = flag_val(&args, "--element-index").and_then(|s| s.parse::<usize>().ok());
                let want_diff = has_flag(&args, "--diff") && !has_flag(&args, "--full-tree");
                let concealed = has_flag(&args, "--concealed");
                let require_rect = scope != "menubar";

                let mut found = Vec::new();
                if let Some(didx) = drill_idx {
                    match resolve_element_by_index(ax_app, scope, target_win.as_ref(), app.pid, wid, didx) {
                        Ok((sub_root, sub_item)) => {
                            let mut seq = didx.saturating_sub(1);
                            walk_ax_with_root(sub_root, &sub_item.path, sub_item.depth, sub_item.depth + max_depth, Some(&roles), query, min_y, require_rect, &mut seq, &mut found);
                            CFRelease(sub_root);
                        }
                        Err(reason) => {
                            if as_json {
                                println!("{{\"ok\":false,\"reason\":{},\"elementIndex\":{}}}", json_escape(reason), didx);
                            } else {
                                eprintln!("ERROR: --element-index {} 無效 ({})", didx, reason);
                            }
                            CFRelease(ax_app);
                            CFRelease(app.obj);
                            process::exit(ExitCode::StaleElement as i32);
                        }
                    }
                } else {
                    let mut seq = 0usize;
                    let roots = collect_roots_for_window(ax_app, scope, target_win.as_ref());
                    for (ri, root) in roots.into_iter().enumerate() {
                        walk_ax_with_root(root, &ri.to_string(), 0, max_depth, Some(&roles), query, min_y, require_rect, &mut seq, &mut found);
                        CFRelease(root);
                    }
                    if found.is_empty() && is_browser_app(Some(&app), app_name) && max_depth < 16 {
                        thread::sleep(Duration::from_millis(150));
                        let mut seq2 = 0usize;
                        let roots2 = collect_roots_for_window(ax_app, scope, target_win.as_ref());
                        for (ri, root) in roots2.into_iter().enumerate() {
                            walk_ax_with_root(root, &ri.to_string(), 0, 16, Some(&roles), query, min_y, require_rect, &mut seq2, &mut found);
                            CFRelease(root);
                        }
                    }
                }

                let all_items: Vec<AXItem> = found.iter().map(|(_, it)| it.clone()).collect();
                save_tree_snapshot(app.pid, wid, &all_items);

                let total_found = all_items.len();
                let (shown_items, truncated) = match max_elems {
                    Some(lim) if all_items.len() > lim => (&all_items[..lim], true),
                    _ => (&all_items[..], false),
                };

                if want_diff {
                    let diff_json = compute_and_save_tree_diff(app.pid, wid, shown_items, concealed);
                    println!("{}", diff_json);
                } else if as_json {
                    let arr: Vec<String> = shown_items.iter().map(|it| it.to_json()).collect();
                    if truncated {
                        println!(
                            "{{\"ok\":true,\"truncated\":true,\"shown\":{},\"total\":{},\"items\":[{}]}}",
                            shown_items.len(),
                            total_found,
                            arr.join(",")
                        );
                    } else {
                        println!("[{}]", arr.join(","));
                    }
                } else {
                    for it in shown_items {
                        println!(
                            "[{}] d={} {} id={} enabled={} title={} desc={} val={} rect=({},{},{},{}) mid=({},{})",
                            it.index, it.depth, it.role, it.identifier, it.enabled, it.title, it.desc, it.value, it.x, it.y, it.width, it.height, it.mid_x, it.mid_y
                        );
                    }
                    if truncated {
                        println!("... {} more not shown (snapshot limit)", total_found - shown_items.len());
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
                    let win = resolve_target_window(app_name, &args).or_else(|| {
                        visible_main_windows(app_name).into_iter().next().or_else(|| {
                            list_visible_windows(Some(app_name), false)
                                .into_iter()
                                .find(|w| w.layer == 0 && w.width >= 100.0 && w.height >= 100.0)
                        })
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

                if let Some(idx_str) = flag_val(&args, "--element-index") {
                    let Some(app_name) = flag_val(&args, "--app") else {
                        eprintln!("ERROR: --element-index 需要配合 --app <AppName>");
                        process::exit(ExitCode::Error as i32);
                    };
                    let Ok(elem_idx) = idx_str.parse::<usize>() else {
                        eprintln!("ERROR: 無效的 --element-index '{}'", idx_str);
                        process::exit(ExitCode::Error as i32);
                    };
                    let Some(app) = find_app(app_name) else {
                        eprintln!("ERROR: 找不到運行中的目標 App '{}'", app_name);
                        process::exit(ExitCode::Error as i32);
                    };
                    enforce_capability_and_bundle(cmd, Some(&app), &policy);
                    let ax_app = AXUIElementCreateApplication(app.pid);
                    enable_web_accessibility(ax_app);
                    let scope = flag_val(&args, "--scope").unwrap_or("window");
                    let target_win = resolve_target_window(app_name, &args);
                    let top_win = target_win.clone().or_else(|| visible_main_windows(app_name).into_iter().next());
                    let wid = top_win.as_ref().map(|w| w.window_id).unwrap_or(0);
                    match resolve_element_by_index(ax_app, scope, target_win.as_ref(), app.pid, wid, elem_idx) {
                        Ok((el, item)) => {
                            check_element_safety(cmd, app_name, &item.role, &item.title, &item.desc, &policy);
                            let err = ax_press(el);
                            if err == K_AX_ERROR_SUCCESS {
                                let ps = collect_post_state_json(Some(app_name));
                                append_audit_log(&policy, cmd, Some(app_name), "axpress_index", false, "allowed", 0);
                                println!(
                                    "{{\"ok\":true,\"method\":\"axpress_index\",\"verified\":\"ax_accepted\",\"focusRestored\":false,\"clicked\":{},\"postState\":{}}}",
                                    item.to_json(),
                                    ps
                                );
                                CFRelease(el);
                                CFRelease(ax_app);
                                CFRelease(app.obj);
                                process::exit(ExitCode::Ok as i32);
                            }
                            let fmode = resolve_focus_mode(&args);
                            if fmode == FocusMode::Never || item.width <= 0 || item.height <= 0 {
                                CFRelease(el);
                                CFRelease(ax_app);
                                CFRelease(app.obj);
                                eprintln!("ERROR: AXPress 失敗 (err={}) 且處於非奪焦模式", err);
                                process::exit(ExitCode::FocusFailed as i32);
                            }
                            if let Some(code) = prepare_focus_steal(&app, ax_app, true) {
                                CFRelease(el);
                                process::exit(code as i32);
                            }
                            click_point(item.mid_x, item.mid_y);
                            let restored = finish_focus_steal();
                            let ps = collect_post_state_json(Some(app_name));
                            append_audit_log(&policy, cmd, Some(app_name), "cgevent_index", restored, "allowed", 0);
                            println!(
                                "{{\"ok\":true,\"method\":\"cgevent_index\",\"focusRestored\":{},\"clicked\":{},\"postState\":{}}}",
                                restored,
                                item.to_json(),
                                ps
                            );
                            CFRelease(el);
                            CFRelease(ax_app);
                            CFRelease(app.obj);
                            process::exit(ExitCode::Ok as i32);
                        }
                        Err(reason) => {
                            if as_json {
                                println!("{{\"ok\":false,\"reason\":{},\"elementIndex\":{}}}", json_escape(reason), elem_idx);
                            } else {
                                eprintln!("ERROR: --element-index {} 無效 ({})", elem_idx, reason);
                            }
                            CFRelease(ax_app);
                            CFRelease(app.obj);
                            process::exit(ExitCode::StaleElement as i32);
                        }
                    }
                }

                let near_text = flag_val(&args, "--near-text");
                let ocr_only = flag_val(&args, "--ocr-text");
                let pure_anchor = near_text.is_some() && flag_val(&args, "--title").is_none() && ocr_only.is_none();
                let title_target = flag_val(&args, "--title").or(ocr_only).or(near_text);
                let (Some(app_name), Some(target_text)) = (flag_val(&args, "--app"), title_target) else {
                    eprintln!("ERROR: 需要 (--app + --title/--ocr-text/--near-text) 或 (--nx + --ny) 或 (--x + --y)");
                    process::exit(ExitCode::Error as i32);
                };
                let Some(app) = find_app(app_name) else {
                    eprintln!("ERROR: 找不到運行中的目標 App '{}'", app_name);
                    process::exit(ExitCode::Error as i32);
                };
                enforce_capability_and_bundle(cmd, Some(&app), &policy);
                let ax_app = AXUIElementCreateApplication(app.pid);
                enable_web_accessibility(ax_app);
                if is_browser_app(Some(&app), app_name) {
                    thread::sleep(Duration::from_millis(120));
                }

                let click_mode = flag_val(&args, "--mode").unwrap_or("auto");
                let fmode = resolve_focus_mode(&args);
                let scope = flag_val(&args, "--scope").unwrap_or("window");
                let target_win = resolve_target_window(app_name, &args);
                let top_win = target_win.clone().or_else(|| visible_main_windows(app_name).into_iter().next());
                let min_y = if target_win.is_some() && flag_val(&args, "--min-y").is_none() {
                    0.0
                } else {
                    default_min_y(flag_val(&args, "--min-y"), Some(&app), app_name, scope, top_win.as_ref().map(|w| w.y))
                };
                let contains_match = has_flag(&args, "--contains");
                let fallback_ocr = has_flag(&args, "--fallback-ocr") || ocr_only.is_some() || near_text.is_some();
                let expect_appear = flag_val(&args, "--expect-appear");
                let expect_disappear = flag_val(&args, "--expect-disappear");

                if ocr_only.is_none() && !pure_anchor {
                    let role_str = flag_val(&args, "--role").unwrap_or("AXButton,AXLink");
                    let roles: HashSet<String> = role_str.split(',').map(|s| s.trim().to_string()).collect();
                    let require_rect = scope != "menubar";

                    let mut found = Vec::new();
                    for root in collect_roots_for_window(ax_app, scope, target_win.as_ref()) {
                        walk_ax(root, 0, 38, Some(&roles), None, min_y, require_rect, &mut found);
                        CFRelease(root);
                    }
                    if found.is_empty() && is_browser_app(Some(&app), app_name) {
                        thread::sleep(Duration::from_millis(250));
                        for root in collect_roots_for_window(ax_app, scope, target_win.as_ref()) {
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
                    let win = target_win.clone().or_else(|| {
                        visible_main_windows(app_name).into_iter().next().or_else(|| {
                            list_visible_windows(Some(app_name), false)
                                .into_iter()
                                .find(|w| w.layer == 0 && w.width >= 100.0 && w.height >= 100.0)
                        })
                    });
                    let region_rect = flag_val(&args, "--region").and_then(parse_rect_arg);
                    let within_box = flag_val(&args, "--within-box").and_then(parse_rect_arg);
                    let dx_off = flag_val(&args, "--dx").and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
                    let dy_off = flag_val(&args, "--dy").and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
                    let tmp_dir = default_verify_dir();
                    let _ = fs::create_dir_all(&tmp_dir);
                    let tmp_shot = format!("{}/ocr_click_rs_{}.png", tmp_dir, process::id());
                    let (cap_ok, _, frame) = capture_region_image(win.as_ref(), region_rect, false, win.is_none(), &tmp_shot);
                    if cap_ok {
                        let (_, boxes) = recognize_ocr_boxes(&tmp_shot, frame);
                        let _ = fs::remove_file(&tmp_shot);
                        let box_ok = |b: &OCRBox| -> bool {
                            if b.y < min_y as i32 {
                                return false;
                            }
                            if let Some(wb) = within_box {
                                if b.mid_x < wb.origin.x || b.mid_x > wb.origin.x + wb.size.width
                                    || b.mid_y < wb.origin.y || b.mid_y > wb.origin.y + wb.size.height
                                {
                                    return false;
                                }
                            }
                            true
                        };
                        let anchor_box: Option<&OCRBox> = near_text.and_then(|anch| {
                            let al = anch.to_lowercase();
                            let anchs: Vec<&OCRBox> = boxes.iter().filter(|b| box_ok(b) && b.text.to_lowercase().contains(&al)).collect();
                            select_match(&anchs, &args).copied()
                        });
                        let picked_box: Option<OCRBox> = if pure_anchor {
                            anchor_box.map(|ab| OCRBox {
                                text: ab.text.clone(),
                                confidence: ab.confidence,
                                x: ab.x,
                                y: ab.y,
                                width: ab.width,
                                height: ab.height,
                                mid_x: ab.mid_x + dx_off,
                                mid_y: ab.mid_y + dy_off,
                            })
                        } else {
                            let mut ocr_matches: Vec<&OCRBox> = boxes
                                .iter()
                                .filter(|b| {
                                    box_ok(b)
                                        && if contains_match {
                                            b.text.to_lowercase().contains(&target_text.to_lowercase())
                                        } else {
                                            b.text == target_text
                                        }
                                })
                                .collect();
                            if let Some(ab) = anchor_box {
                                ocr_matches.sort_by(|a, b| {
                                    let da = (a.mid_x - ab.mid_x).powi(2) + (a.mid_y - ab.mid_y).powi(2);
                                    let db = (b.mid_x - ab.mid_x).powi(2) + (b.mid_y - ab.mid_y).powi(2);
                                    da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                                });
                            }
                            if anchor_box.is_some() && flag_val(&args, "--index").is_none() && !has_flag(&args, "--last") {
                                ocr_matches.first().map(|&b_ref| b_ref.clone())
                            } else {
                                select_match(&ocr_matches, &args).map(|&b_ref| b_ref.clone())
                            }
                            .map(|mut hb| {
                                hb.mid_x += dx_off;
                                hb.mid_y += dy_off;
                                hb
                            })
                        };
                        if let Some(hit_box) = picked_box {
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

            "set-value" => {
                let Some(app_name) = flag_val(&args, "--app") else {
                    eprintln!("ERROR: --app 必填");
                    process::exit(ExitCode::Error as i32);
                };
                let raw_val = if let Some(v) = flag_val(&args, "--value") {
                    v.to_string()
                } else if has_flag(&args, "--stdin") {
                    let mut buf = String::new();
                    let _ = std::io::stdin().read_to_string(&mut buf);
                    buf
                } else {
                    eprintln!("ERROR: 需要 --value <str> 或 --stdin");
                    process::exit(ExitCode::Error as i32);
                };
                let Some(app) = find_app(app_name) else {
                    eprintln!("ERROR: 找不到運行中的目標 App '{}'", app_name);
                    process::exit(ExitCode::Error as i32);
                };
                enforce_capability_and_bundle(cmd, Some(&app), &policy);
                let ax_app = AXUIElementCreateApplication(app.pid);
                enable_web_accessibility(ax_app);
                let scope = flag_val(&args, "--scope").unwrap_or("window");
                let target_win = resolve_target_window(app_name, &args);
                let top_win = target_win.clone().or_else(|| visible_main_windows(app_name).into_iter().next());
                let wid = top_win.as_ref().map(|w| w.window_id).unwrap_or(0);
                let concealed = has_flag(&args, "--concealed");

                let target_el: Option<(AXUIElementRef, AXItem)> = if let Some(idx_s) = flag_val(&args, "--element-index") {
                    let Ok(eidx) = idx_s.parse::<usize>() else {
                        eprintln!("ERROR: 無效的 --element-index '{}'", idx_s);
                        process::exit(ExitCode::Error as i32);
                    };
                    match resolve_element_by_index(ax_app, scope, target_win.as_ref(), app.pid, wid, eidx) {
                        Ok(pair) => Some(pair),
                        Err(reason) => {
                            if as_json {
                                println!("{{\"ok\":false,\"reason\":{},\"elementIndex\":{}}}", json_escape(reason), eidx);
                            } else {
                                eprintln!("ERROR: --element-index {} 無效 ({})", eidx, reason);
                            }
                            CFRelease(ax_app);
                            CFRelease(app.obj);
                            process::exit(ExitCode::StaleElement as i32);
                        }
                    }
                } else if let Some(t) = flag_val(&args, "--title") {
                    let role_str = flag_val(&args, "--role").unwrap_or("AXTextField,AXTextArea,AXComboBox,AXSearchField");
                    let roles: HashSet<String> = role_str.split(',').map(|s| s.trim().to_string()).collect();
                    let contains_match = has_flag(&args, "--contains");
                    let mut found = Vec::new();
                    let mut seq = 0usize;
                    for (ri, r) in collect_roots_for_window(ax_app, scope, target_win.as_ref()).into_iter().enumerate() {
                        walk_ax_with_root(r, &ri.to_string(), 0, 38, Some(&roles), None, 0.0, false, &mut seq, &mut found);
                        CFRelease(r);
                    }
                    let m: Vec<&(AXUIElementRef, AXItem)> = found.iter().filter(|(_, it)| match_field(it, t, contains_match)).collect();
                    let picked = select_match(&m, &args).map(|&&(el, ref it)| {
                        CFRetain(el);
                        (el, it.clone())
                    });
                    free_ax_matches(found);
                    picked
                } else {
                    eprintln!("ERROR: 需要 --element-index <n> 或 --title <text>");
                    process::exit(ExitCode::Error as i32);
                };

                let Some((el, item)) = target_el else {
                    CFRelease(ax_app);
                    CFRelease(app.obj);
                    eprintln!("ERROR: 找不到目標可寫入元件");
                    process::exit(ExitCode::NotFound as i32);
                };

                check_element_safety(cmd, app_name, &item.role, &item.title, &item.desc, &policy);
                if !ax_is_settable(el, "AXValue") {
                    CFRelease(el);
                    CFRelease(ax_app);
                    CFRelease(app.obj);
                    if as_json {
                        println!("{{\"ok\":false,\"reason\":\"axvalue_not_settable\",\"element\":{}}}", item.to_json());
                    } else {
                        eprintln!("ERROR: 元件 {} ({}) 的 AXValue 不可寫入", item.role, item.index);
                    }
                    process::exit(ExitCode::Error as i32);
                }
                let err = ax_set_str(el, "AXValue", &raw_val);
                let ok = err == K_AX_ERROR_SUCCESS;
                let audit_tag = if concealed { "set_value_concealed" } else { "set_value" };
                append_audit_log(&policy, cmd, Some(app_name), audit_tag, false, if ok { "allowed" } else { "failed" }, if ok { 0 } else { 1 });
                if as_json {
                    println!(
                        "{{\"ok\":{},\"method\":\"ax_set_value\",\"axError\":{},\"chars\":{},\"concealed\":{},\"focusRestored\":false,\"element\":{}}}",
                        ok,
                        err,
                        raw_val.chars().count(),
                        concealed,
                        item.to_json()
                    );
                } else {
                    println!("SET_VALUE ok={} err={} chars={}", ok, err, raw_val.chars().count());
                }
                CFRelease(el);
                CFRelease(ax_app);
                CFRelease(app.obj);
                process::exit(if ok { ExitCode::Ok as i32 } else { ExitCode::Error as i32 });
            }

            "action" => {
                let Some(app_name) = flag_val(&args, "--app") else {
                    eprintln!("ERROR: --app 必填");
                    process::exit(ExitCode::Error as i32);
                };
                let list_only = has_flag(&args, "--list-actions");
                let act_name = flag_val(&args, "--action");
                if !list_only && act_name.is_none() {
                    eprintln!("ERROR: 需要 --action <AXAction> 或 --list-actions");
                    process::exit(ExitCode::Error as i32);
                }
                let Some(app) = find_app(app_name) else {
                    eprintln!("ERROR: 找不到運行中的目標 App '{}'", app_name);
                    process::exit(ExitCode::Error as i32);
                };
                enforce_capability_and_bundle_ex(cmd, Some(&app), &policy, !list_only);
                let ax_app = AXUIElementCreateApplication(app.pid);
                enable_web_accessibility(ax_app);
                let scope = flag_val(&args, "--scope").unwrap_or("window");
                let target_win = resolve_target_window(app_name, &args);
                let top_win = target_win.clone().or_else(|| visible_main_windows(app_name).into_iter().next());
                let wid = top_win.as_ref().map(|w| w.window_id).unwrap_or(0);

                let target_el: Option<(AXUIElementRef, AXItem)> = if let Some(idx_s) = flag_val(&args, "--element-index") {
                    let Ok(eidx) = idx_s.parse::<usize>() else {
                        eprintln!("ERROR: 無效的 --element-index '{}'", idx_s);
                        process::exit(ExitCode::Error as i32);
                    };
                    match resolve_element_by_index(ax_app, scope, target_win.as_ref(), app.pid, wid, eidx) {
                        Ok(pair) => Some(pair),
                        Err(reason) => {
                            if as_json {
                                println!("{{\"ok\":false,\"reason\":{},\"elementIndex\":{}}}", json_escape(reason), eidx);
                            } else {
                                eprintln!("ERROR: --element-index {} 無效 ({})", eidx, reason);
                            }
                            CFRelease(ax_app);
                            CFRelease(app.obj);
                            process::exit(ExitCode::StaleElement as i32);
                        }
                    }
                } else if let Some(t) = flag_val(&args, "--title") {
                    let role_str = flag_val(&args, "--role").unwrap_or("AXButton,AXLink,AXMenuItem,AXDisclosureTriangle,AXSlider,AXTextField");
                    let roles: HashSet<String> = role_str.split(',').map(|s| s.trim().to_string()).collect();
                    let contains_match = has_flag(&args, "--contains");
                    let mut found = Vec::new();
                    let mut seq = 0usize;
                    for (ri, r) in collect_roots_for_window(ax_app, scope, target_win.as_ref()).into_iter().enumerate() {
                        walk_ax_with_root(r, &ri.to_string(), 0, 38, Some(&roles), None, 0.0, false, &mut seq, &mut found);
                        CFRelease(r);
                    }
                    let m: Vec<&(AXUIElementRef, AXItem)> = found.iter().filter(|(_, it)| match_field(it, t, contains_match)).collect();
                    let picked = select_match(&m, &args).map(|&&(el, ref it)| {
                        CFRetain(el);
                        (el, it.clone())
                    });
                    free_ax_matches(found);
                    picked
                } else {
                    eprintln!("ERROR: 需要 --element-index <n> 或 --title <text>");
                    process::exit(ExitCode::Error as i32);
                };

                let Some((el, item)) = target_el else {
                    CFRelease(ax_app);
                    CFRelease(app.obj);
                    eprintln!("ERROR: 找不到目標元件");
                    process::exit(ExitCode::NotFound as i32);
                };

                let available = ax_action_names(el);
                if list_only {
                    if as_json {
                        let aj: Vec<String> = available.iter().map(|s| json_escape(s)).collect();
                        println!("{{\"ok\":true,\"actions\":[{}],\"element\":{}}}", aj.join(","), item.to_json());
                    } else {
                        println!("ACTIONS({}): {:?}", item.index, available);
                    }
                    CFRelease(el);
                    CFRelease(ax_app);
                    CFRelease(app.obj);
                    process::exit(ExitCode::Ok as i32);
                }

                let act = act_name.unwrap();
                check_element_safety(cmd, app_name, &item.role, &item.title, &item.desc, &policy);
                let err = ax_perform(el, act);
                let ok = err == K_AX_ERROR_SUCCESS;
                append_audit_log(&policy, cmd, Some(app_name), act, false, if ok { "allowed" } else { "failed" }, if ok { 0 } else { 1 });
                if as_json {
                    let aj: Vec<String> = available.iter().map(|s| json_escape(s)).collect();
                    println!(
                        "{{\"ok\":{},\"action\":{},\"axError\":{},\"focusRestored\":false,\"availableActions\":[{}],\"element\":{}}}",
                        ok,
                        json_escape(act),
                        err,
                        aj.join(","),
                        item.to_json()
                    );
                } else {
                    println!("ACTION {} ok={} err={}", act, ok, err);
                }
                CFRelease(el);
                CFRelease(ax_app);
                CFRelease(app.obj);
                process::exit(if ok { ExitCode::Ok as i32 } else { ExitCode::Error as i32 });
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
                        let target_win = resolve_target_window(app_name, &args);
                        let top_win = target_win.clone().or_else(|| visible_main_windows(app_name).into_iter().next());
                        let min_y = if target_win.is_some() && flag_val(&args, "--min-y").is_none() {
                            0.0
                        } else {
                            default_min_y(flag_val(&args, "--min-y"), Some(&app), app_name, "window", top_win.as_ref().map(|w| w.y))
                        };
                        let contains_match = has_flag(&args, "--contains");
                        let mut found = Vec::new();
                        for r in collect_roots_for_window(ax_app, "window", target_win.as_ref()) {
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

                let target_win = resolve_target_window(app_name, &args);
                let (sx, sy) = if let (Some(nxs), Some(nys)) = (flag_val(&args, "--nx"), flag_val(&args, "--ny")) {
                    let (Ok(nx), Ok(ny)) = (nxs.parse::<f64>(), nys.parse::<f64>()) else {
                        eprintln!("ERROR: --nx/--ny 需為數字 (0..1000)");
                        process::exit(ExitCode::Error as i32);
                    };
                    let Some(w) = target_win.clone().or_else(|| visible_main_windows(app_name).into_iter().next()).or_else(|| {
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
                } else if let Some(w) = target_win.clone().or_else(|| visible_main_windows(app_name).into_iter().next()).or_else(|| {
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
                let enabled_t = flag_val(&args, "--enabled");
                let win_title_t = flag_val(&args, "--window-title");
                let ocr_appear_t = flag_val(&args, "--ocr-appear");
                let ocr_disappear_t = flag_val(&args, "--ocr-disappear");
                let Some(app_name) = flag_val(&args, "--app") else {
                    eprintln!("ERROR: --app 必填");
                    process::exit(ExitCode::Error as i32);
                };
                if appear_t.is_none() && disappear_t.is_none() && enabled_t.is_none() && win_title_t.is_none() && ocr_appear_t.is_none() && ocr_disappear_t.is_none() {
                    eprintln!("ERROR: 需要 --appear / --disappear / --enabled / --window-title / --ocr-appear / --ocr-disappear");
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
                let target_win = resolve_target_window(app_name, &args);
                let region_rect = flag_val(&args, "--region").and_then(parse_rect_arg);
                let role_str = flag_val(&args, "--role").unwrap_or("AXButton,AXStaticText,AXLink,AXTextField,AXTextArea");
                let roles: HashSet<String> = role_str.split(',').map(|s| s.trim().to_string()).collect();
                let timeout_sec = flag_val(&args, "--timeout").and_then(|s| s.parse::<f64>().ok()).unwrap_or(45.0);
                let interval_sec = flag_val(&args, "--interval").and_then(|s| s.parse::<f64>().ok()).unwrap_or(2.0).max(0.5);
                let tail_n = flag_val(&args, "--tail").and_then(|s| s.parse::<usize>().ok()).unwrap_or(25);

                let deadline = Instant::now() + Duration::from_secs_f64(timeout_sec);
                let mut auto_pressed: Vec<String> = Vec::new();
                let mut met = false;
                let mut last_items: Vec<AXItem>;
                let mut last_frame_hash: Option<u64> = None;
                let mut cached_ocr_text = String::new();
                let tmp_wait_shot = format!("{}/wait_ocr_rs_{}.png", default_verify_dir(), process::id());
                let need_ocr_poll = ocr_appear_t.is_some() || ocr_disappear_t.is_some();

                loop {
                    let mut found = Vec::new();
                    if appear_t.is_some() || disappear_t.is_some() || enabled_t.is_some() || !auto_press.is_empty() {
                        for root in collect_roots_for_window(ax_app, scope, target_win.as_ref()) {
                            walk_ax(root, 0, 38, Some(&roles), None, 0.0, false, &mut found);
                            CFRelease(root);
                        }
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

                    if need_ocr_poll {
                        let w = target_win.clone().or_else(|| visible_main_windows(app_name).into_iter().next());
                        let _ = fs::create_dir_all(default_verify_dir());
                        let (cap_ok, _, frame) = capture_region_image(w.as_ref(), region_rect, false, w.is_none(), &tmp_wait_shot);
                        if cap_ok {
                            let h = fnv1a_file_hash(&tmp_wait_shot);
                            if h.is_some() && h != last_frame_hash {
                                last_frame_hash = h;
                                let (txt, _) = recognize_ocr_boxes(&tmp_wait_shot, frame);
                                cached_ocr_text = txt;
                            }
                        }
                    }

                    let appear_ok = appear_t
                        .map(|t| last_items.iter().any(|it| match_field(it, t, true)))
                        .unwrap_or(true);
                    let disappear_ok = disappear_t
                        .map(|t| !last_items.is_empty() && !last_items.iter().any(|it| match_field(it, t, true)))
                        .unwrap_or(true);
                    let enabled_ok = enabled_t
                        .map(|t| last_items.iter().any(|it| it.enabled && match_field(it, t, true)))
                        .unwrap_or(true);
                    let win_title_ok = win_title_t
                        .map(|t| {
                            let tl = t.to_lowercase();
                            list_visible_windows(Some(app_name), false)
                                .iter()
                                .any(|w| w.title.to_lowercase().contains(&tl))
                        })
                        .unwrap_or(true);
                    let ocr_appear_ok = ocr_appear_t
                        .map(|t| cached_ocr_text.to_lowercase().contains(&t.to_lowercase()))
                        .unwrap_or(true);
                    let ocr_disappear_ok = ocr_disappear_t
                        .map(|t| !cached_ocr_text.is_empty() && !cached_ocr_text.to_lowercase().contains(&t.to_lowercase()))
                        .unwrap_or(true);
                    if appear_ok && disappear_ok && enabled_ok && win_title_ok && ocr_appear_ok && ocr_disappear_ok {
                        met = true;
                        break;
                    }
                    if Instant::now() >= deadline {
                        break;
                    }
                    thread::sleep(Duration::from_secs_f64(interval_sec));
                }
                let _ = fs::remove_file(&tmp_wait_shot);

                let mut shot_path = String::new();
                if let Some(cap_out) = flag_val(&args, "--capture-out") {
                    let w = target_win.clone().or_else(|| visible_main_windows(app_name).into_iter().next());
                    let (ok, _, _) = capture_region_image(w.as_ref(), region_rect, false, w.is_none(), cap_out);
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

                let target_win = resolve_target_window(app_name, &args);
                let mut wins = if let Some(tw) = target_win { vec![tw] } else { visible_main_windows(app_name) };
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
                let region_rect = flag_val(&args, "--region").and_then(parse_rect_arg);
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

                let (cap_ok, method, frame) = capture_region_image(win, region_rect, bounds_mode, full_mode, &out_path);
                if !cap_ok {
                    eprintln!("ERROR: 截圖失敗 ({})", method);
                    process::exit(ExitCode::CaptureOrPerm as i32);
                }

                let ann_flag = args.iter().find_map(|a| {
                    if a == "--annotated" {
                        Some("hybrid".to_string())
                    } else if let Some(rest) = a.strip_prefix("--annotated=") {
                        Some(rest.to_lowercase())
                    } else {
                        None
                    }
                });
                let max_marks = flag_val(&args, "--max-marks").and_then(|s| s.parse::<usize>().ok()).unwrap_or(60);
                let want_boxes = has_flag(&args, "--boxes");
                let want_ocr = has_flag(&args, "--ocr") || want_boxes || matches!(ann_flag.as_deref(), Some("hybrid") | Some("ocr"));
                let (ocr_text, boxes) = if want_ocr {
                    recognize_ocr_boxes(&out_path, frame)
                } else {
                    (String::new(), Vec::new())
                };
                let wid = win.map(|w| w.window_id).unwrap_or(0);

                let mut ann_path_out: Option<String> = None;
                let mut som_marks: Vec<som::SomMark> = Vec::new();
                if let Some(ref ann_mode) = ann_flag {
                    if ann_mode != "ocr" {
                        if let Some(app) = find_app(app_name) {
                            let ax_app = AXUIElementCreateApplication(app.pid);
                            enable_web_accessibility(ax_app);
                            let mut ax_pairs: Vec<(AXUIElementRef, AXItem)> = Vec::new();
                            let mut seq = 0usize;
                            let roles: HashSet<String> = ["AXButton", "AXLink", "AXTextField", "AXTextArea", "AXCheckBox", "AXRadioButton", "AXPopUpButton", "AXMenuItem", "AXTab"]
                                .iter().map(|s| s.to_string()).collect();
                            let roots = collect_roots_for_window(ax_app, "window", win);
                            for r in &roots {
                                walk_ax_with_root(*r, "0", 0, 24, Some(&roles), None, 0.0, true, &mut seq, &mut ax_pairs);
                            }
                            for r in roots {
                                CFRelease(r);
                            }
                            CFRelease(ax_app);
                            CFRelease(app.obj);
                            let fx0 = frame.origin.x as i32;
                            let fy0 = frame.origin.y as i32;
                            let fx1 = (frame.origin.x + frame.size.width) as i32;
                            let fy1 = (frame.origin.y + frame.size.height) as i32;
                            for (_, it) in &ax_pairs {
                                if som_marks.len() >= max_marks {
                                    break;
                                }
                                if !it.enabled || it.width < 4 || it.height < 4 {
                                    continue;
                                }
                                if it.x + it.width < fx0 || it.x > fx1 || it.y + it.height < fy0 || it.y > fy1 {
                                    continue;
                                }
                                let txt = if !it.title.is_empty() { it.title.clone() } else { it.desc.clone() };
                                let idx_num = som_marks.len() + 1;
                                som_marks.push(som::SomMark {
                                    label: format!("[{}]", idx_num),
                                    source: "ax".to_string(),
                                    element_index: Some(it.index),
                                    text: txt,
                                    x: it.x,
                                    y: it.y,
                                    width: it.width,
                                    height: it.height,
                                    mid_x: it.mid_x,
                                    mid_y: it.mid_y,
                                });
                            }
                            free_ax_matches(ax_pairs);
                        }
                    }
                    if ann_mode != "ax" {
                        for b in &boxes {
                            if som_marks.len() >= max_marks {
                                break;
                            }
                            if b.width < 4 || b.height < 4 {
                                continue;
                            }
                            let dup = som_marks.iter().any(|m| {
                                som::box_iou(m.x, m.y, m.width, m.height, b.x, b.y, b.width, b.height) > 0.35
                            });
                            if dup {
                                continue;
                            }
                            let idx_num = som_marks.len() + 1;
                            som_marks.push(som::SomMark {
                                label: format!("[{}]", idx_num),
                                source: "ocr".to_string(),
                                element_index: None,
                                text: b.text.clone(),
                                x: b.x,
                                y: b.y,
                                width: b.width,
                                height: b.height,
                                mid_x: b.mid_x,
                                mid_y: b.mid_y,
                            });
                        }
                    }
                    let dst = format!("{}.annotated.png", out_path.strip_suffix(".png").unwrap_or(&out_path));
                    if som::annotate_png(&out_path, &dst, frame.origin.x, frame.origin.y, &som_marks) {
                        ann_path_out = Some(dst);
                    }
                }

                if as_json {
                    let marks_json: Vec<String> = som_marks.iter().map(|m| {
                        let ei = match m.element_index {
                            Some(i) => i.to_string(),
                            None => "null".to_string(),
                        };
                        format!(
                            "{{\"label\":{},\"source\":{},\"elementIndex\":{},\"text\":{},\"x\":{},\"y\":{},\"width\":{},\"height\":{},\"midX\":{:.1},\"midY\":{:.1}}}",
                            json_escape(&m.label),
                            json_escape(&m.source),
                            ei,
                            json_escape(&m.text),
                            m.x, m.y, m.width, m.height, m.mid_x, m.mid_y
                        )
                    }).collect();
                    let ann_field = match &ann_path_out {
                        Some(p) => json_escape(p),
                        None => "null".to_string(),
                    };
                    if ann_flag.is_some() {
                        println!(
                            "{{\"ok\":true,\"windowId\":{},\"path\":{},\"annotatedPath\":{},\"method\":{},\"ocr\":{},\"marks\":[{}]}}",
                            wid,
                            json_escape(&out_path),
                            ann_field,
                            json_escape(method),
                            json_escape(&ocr_text),
                            marks_json.join(",")
                        );
                    } else if want_boxes {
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
                    if let Some(ref ap) = ann_path_out {
                        println!("ANNOTATED: {} (marks={})", ap, som_marks.len());
                    }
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

            "launch-app" => {
                let Some(app_name) = flag_val(&args, "--app") else {
                    eprintln!("ERROR: 需要 --app <AppName|BundleId>");
                    process::exit(ExitCode::Error as i32);
                };
                if let Some(existing) = find_app(app_name) {
                    enforce_capability_and_bundle(cmd, Some(&existing), &policy);
                    if as_json {
                        println!(
                            "{{\"ok\":true,\"alreadyRunning\":true,\"pid\":{},\"bundleId\":{},\"localizedName\":{},\"focusRestored\":false}}",
                            existing.pid,
                            json_escape(&existing.bundle_id),
                            json_escape(&existing.localized_name)
                        );
                    } else {
                        println!("ALREADY_RUNNING: {} (pid={}, bundleId={})", existing.localized_name, existing.pid, existing.bundle_id);
                    }
                    CFRelease(existing.obj);
                    process::exit(ExitCode::Ok as i32);
                }
                let prev_front = frontmost_app();
                let is_bundle = app_name.contains('.');
                let flag = if is_bundle { "-b" } else { "-a" };
                let out = Command::new("/usr/bin/open")
                    .args(["-g", "-j", flag, app_name])
                    .output();
                let ok = out.as_ref().map(|o| o.status.success()).unwrap_or(false);
                let err_str = out
                    .as_ref()
                    .map(|o| String::from_utf8_lossy(&o.stderr).trim().to_string())
                    .unwrap_or_else(|e| e.to_string());
                if !ok {
                    if as_json {
                        println!("{{\"ok\":false,\"reason\":\"launch_failed\",\"error\":{}}}", json_escape(&err_str));
                    } else {
                        eprintln!("ERROR: 啟動 '{}' 失敗: {}", app_name, err_str);
                    }
                    process::exit(ExitCode::Error as i32);
                }
                thread::sleep(Duration::from_millis(350));
                if let Some((ppid, pobj, _)) = prev_front {
                    let cur = frontmost_app();
                    let stolen = cur.as_ref().map(|(cpid, _, _)| *cpid != ppid).unwrap_or(false);
                    if let Some((_, cobj, _)) = cur {
                        CFRelease(cobj);
                    }
                    if stolen {
                        let f_act: unsafe extern "C" fn(Id, Sel, usize) -> u8 = mem::transmute(objc_msgSend as *const c_void);
                        let _ = f_act(pobj, sel("activateWithOptions:"), 2);
                    }
                    CFRelease(pobj);
                }
                let launched = find_app(app_name);
                let (pid, bid, lname) = if let Some(ref a) = launched {
                    (a.pid, a.bundle_id.clone(), a.localized_name.clone())
                } else {
                    (0, String::new(), app_name.to_string())
                };
                if let Some(a) = launched {
                    CFRelease(a.obj);
                }
                append_audit_log(&policy, cmd, Some(&lname), "launch_app", true, "allowed", ExitCode::Ok as i32);
                if as_json {
                    println!(
                        "{{\"ok\":true,\"alreadyRunning\":false,\"pid\":{},\"bundleId\":{},\"localizedName\":{},\"background\":true}}",
                        pid,
                        json_escape(&bid),
                        json_escape(&lname)
                    );
                } else {
                    println!("LAUNCHED_BACKGROUND: {} (pid={}, bundleId={})", lname, pid, bid);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn svec(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn test_banned_focus_flag_and_equals_form_policy_blocked() {
        assert_eq!(detect_banned_focus_flag(&svec(&["click", "--focus=always"])), Some("--focus always"));
        assert_eq!(detect_banned_focus_flag(&svec(&["click", "--focus", "ALWAYS"])), Some("--focus always"));
        assert_eq!(detect_banned_focus_flag(&svec(&["click", "--focus", "never", "--focus=always"])), Some("--focus always"));
        assert_eq!(detect_banned_focus_flag(&svec(&["click", "--mode=CGEvent"])), Some("--mode cgevent"));
        assert_eq!(detect_banned_focus_flag(&svec(&["click", "--force-focus"])), Some("--force-focus"));
        assert_eq!(detect_banned_focus_flag(&svec(&["click", "--no-restore-focus"])), Some("--no-restore-focus"));
        assert_eq!(detect_banned_focus_flag(&svec(&["click", "--activate"])), Some("--activate"));
        assert_eq!(detect_banned_focus_flag(&svec(&["click", "--focus=fallback"])), None);
        assert_eq!(resolve_focus_mode(&svec(&["click", "--focus=fallback"])), FocusMode::Fallback);
    }

    #[test]
    fn test_parse_policy_config_repeated_and_equals_bundles() {
        let args = svec(&[
            "click",
            "--deny-bundle", "com.apple.Safari",
            "--deny-bundle=com.google.Chrome",
            "--allow-bundle=com.apple.TextEdit",
            "--allow-bundle", "org.alacritty",
            "--deny-actions=paste",
            "--deny-actions", "key,scroll",
        ]);
        let cfg = parse_policy_config(&args);
        assert!(cfg.deny_bundles.contains("com.apple.safari"));
        assert!(cfg.deny_bundles.contains("com.google.chrome"));
        assert!(cfg.allow_bundles.contains("com.apple.textedit"));
        assert!(cfg.allow_bundles.contains("org.alacritty"));
        assert!(cfg.deny_actions.contains("paste"));
        assert!(cfg.deny_actions.contains("key"));
        assert!(cfg.deny_actions.contains("scroll"));
    }

    #[test]
    fn test_parse_rect_arg_valid_and_malformed_bounds() {
        let r = parse_rect_arg("10, 20.5, 100, 50").expect("valid rect");
        assert_eq!(r.origin.x, 10.0);
        assert_eq!(r.size.width, 100.0);
        assert!(parse_rect_arg("0,0,0,10").is_none());
        assert!(parse_rect_arg("0,0,-5,10").is_none());
        assert!(parse_rect_arg("NaN,0,10,10").is_none());
        assert!(parse_rect_arg("0,0,NaN,10").is_none());
        assert!(parse_rect_arg("0,0,inf,10").is_none());
        assert!(parse_rect_arg("1,2,bad,3,4").is_none());
    }

    #[test]
    fn test_bundle_pattern_matches_boundaries() {
        assert!(bundle_pattern_matches("com.apple.Safari", "com.apple.safari"));
        assert!(bundle_pattern_matches("com.1password.browser", "com.1password."));
        assert!(bundle_pattern_matches("com.apple.Safari.WebContent", "com.apple.Safari"));
        assert!(!bundle_pattern_matches("com.apple.Safari2", "com.apple.Safari"));
        assert!(!bundle_pattern_matches("com.apple.Safari", "."));
        assert!(!bundle_pattern_matches("com.apple.Safari", "..."));
        assert!(bundle_pattern_matches(" com.apple.Notes ", "com.apple.notes"));
    }

    #[test]
    fn test_parse_tree_snapshot_str_ttl_and_header() {
        let valid = "#ts=1000\n0\t0/1\tAXButton\tid1\t1a\t10\t20\t30\t40\n";
        let entries = parse_tree_snapshot_str(valid, 1005, 30).expect("valid snapshot");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].index, 0);
        assert_eq!(entries[0].title_hash, 0x1a);
        assert_eq!(parse_tree_snapshot_str(valid, 1040, 30).err(), Some("snapshot_expired"));
        assert_eq!(parse_tree_snapshot_str(valid, 950, 30).err(), Some("snapshot_expired"));
        assert_eq!(parse_tree_snapshot_str("no_header\n0\t0/1\tAXButton\tid1\t1a\t10\t20\t30\t40\n", 1005, 30).err(), Some("snapshot_invalid_header"));
    }
}
