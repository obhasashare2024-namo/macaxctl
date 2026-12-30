//! Pure stdlib MCP Server (JSON-RPC 2.0 over stdio) with RAII AutoreleasePool & Server-Pinned Policy.
use std::env;
use std::ffi::c_void;
use std::io::{self, BufRead, Write};
use std::process::{Command, Stdio};

use crate::json::{json_escape, json_raw_id, parse_json, JsonVal};

extern "C" {
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

struct AutoreleasePool(*mut c_void);

impl AutoreleasePool {
    fn new() -> Self {
        Self(unsafe { objc_autoreleasePoolPush() })
    }
}

impl Drop for AutoreleasePool {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { objc_autoreleasePoolPop(self.0) };
        }
    }
}

struct PinnedPolicy {
    read_only: bool,
    safety_guard: bool,
    concealed: bool,
    deny_bundles: Vec<String>,
    allow_bundles: Vec<String>,
}

impl PinnedPolicy {
    fn from_args(args: &[String]) -> Self {
        let mut p = Self {
            read_only: args.iter().any(|a| a == "--read-only"),
            safety_guard: args.iter().any(|a| a == "--safety-guard"),
            concealed: args.iter().any(|a| a == "--concealed"),
            deny_bundles: Vec::new(),
            allow_bundles: Vec::new(),
        };
        let mut i = 0;
        while i < args.len() {
            let a = args[i].as_str();
            if let Some(val) = a.strip_prefix("--deny-bundle=") {
                if !val.is_empty() {
                    p.deny_bundles.push(val.to_string());
                }
                i += 1;
            } else if let Some(val) = a.strip_prefix("--allow-bundle=") {
                if !val.is_empty() {
                    p.allow_bundles.push(val.to_string());
                }
                i += 1;
            } else if a == "--deny-bundle" && i + 1 < args.len() && !args[i + 1].starts_with("--") {
                p.deny_bundles.push(args[i + 1].clone());
                i += 2;
            } else if a == "--allow-bundle" && i + 1 < args.len() && !args[i + 1].starts_with("--") {
                p.allow_bundles.push(args[i + 1].clone());
                i += 2;
            } else {
                i += 1;
            }
        }
        p
    }

    fn append_cli_flags(&self, cmd_args: &mut Vec<String>) {
        if self.read_only { cmd_args.push("--read-only".to_string()); }
        if self.safety_guard { cmd_args.push("--safety-guard".to_string()); }
        if self.concealed { cmd_args.push("--concealed".to_string()); }
        for b in &self.deny_bundles {
            cmd_args.push("--deny-bundle".to_string());
            cmd_args.push(b.clone());
        }
        for b in &self.allow_bundles {
            cmd_args.push("--allow-bundle".to_string());
            cmd_args.push(b.clone());
        }
    }
}

fn is_mutating_tool(name: &str) -> bool {
    matches!(name, "click" | "set_value" | "action" | "paste" | "key" | "scroll" | "launch_app")
}

pub fn tools_schema_json(read_only_only: bool) -> String {
    let all = vec![
        ("doctor", "Diagnose macOS Accessibility, Screen Recording, displays, and target app status.", r#"{"type":"object","properties":{"app":{"type":"string"}},"additionalProperties":false}"#),
        ("status", "List visible windows of running apps or a specific app.", r#"{"type":"object","properties":{"app":{"type":"string"},"all_spaces":{"type":"boolean"}},"additionalProperties":false}"#),
        ("tree", "Inspect Accessibility tree with deterministic elementIndex, optional query/max_elements/diff.", r#"{"type":"object","properties":{"app":{"type":"string"},"window_id":{"type":"integer"},"element_index":{"type":"integer"},"max_elements":{"type":"integer"},"diff":{"type":"boolean"},"full_tree":{"type":"boolean"},"query":{"type":"string"},"role":{"type":"string"},"scope":{"type":"string"}},"required":["app"],"additionalProperties":false}"#),
        ("capture", "Capture window or region screenshot with optional local Vision OCR, boxes, and SoM annotated PNG.", r#"{"type":"object","properties":{"app":{"type":"string"},"window_id":{"type":"integer"},"region":{"type":"string"},"out":{"type":"string"},"ocr":{"type":"boolean"},"boxes":{"type":"boolean"},"annotated":{"type":"string"},"max_marks":{"type":"integer"}},"required":["app"],"additionalProperties":false}"#),
        ("wait", "Wait for AX element appear/disappear/enabled, window title, or Vision OCR text.", r#"{"type":"object","properties":{"app":{"type":"string"},"window_id":{"type":"integer"},"appear":{"type":"string"},"disappear":{"type":"string"},"enabled":{"type":"string"},"window_title":{"type":"string"},"ocr_appear":{"type":"string"},"ocr_disappear":{"type":"string"},"region":{"type":"string"},"timeout":{"type":"number"}},"required":["app"],"additionalProperties":false}"#),
        ("click", "Zero-Focus AXPress click (or fallback CGEvent restore) by element_index, title, or OCR anchor.", r#"{"type":"object","properties":{"app":{"type":"string"},"window_id":{"type":"integer"},"element_index":{"type":"integer"},"title":{"type":"string"},"ocr_text":{"type":"string"},"near_text":{"type":"string"},"dx":{"type":"integer"},"dy":{"type":"integer"},"within_box":{"type":"string"},"safety_ack":{"type":"string"}},"required":["app"],"additionalProperties":false}"#),
        ("set_value", "Zero-Focus direct AXValue write to an editable element by element_index or title.", r#"{"type":"object","properties":{"app":{"type":"string"},"window_id":{"type":"integer"},"element_index":{"type":"integer"},"title":{"type":"string"},"value":{"type":"string"},"concealed":{"type":"boolean"},"safety_ack":{"type":"string"}},"required":["app","value"],"additionalProperties":false}"#),
        ("action", "List or perform native AX actions (AXShowMenu, AXIncrement, AXConfirm, etc.).", r#"{"type":"object","properties":{"app":{"type":"string"},"window_id":{"type":"integer"},"element_index":{"type":"integer"},"title":{"type":"string"},"action":{"type":"string"},"list_actions":{"type":"boolean"},"safety_ack":{"type":"string"}},"required":["app"],"additionalProperties":false}"#),
        ("paste", "Paste UTF-8 text into an input element with optional concealed/clipboard-restore.", r#"{"type":"object","properties":{"app":{"type":"string"},"window_id":{"type":"integer"},"text":{"type":"string"},"title":{"type":"string"},"submit":{"type":"boolean"},"restore_clipboard":{"type":"boolean"},"concealed":{"type":"boolean"},"safety_ack":{"type":"string"}},"required":["app","text"],"additionalProperties":false}"#),
        ("key", "Send a single key press with optional modifiers.", r#"{"type":"object","properties":{"app":{"type":"string"},"key":{"type":"string"},"cmd":{"type":"boolean"},"shift":{"type":"boolean"},"opt":{"type":"boolean"},"ctrl":{"type":"boolean"}},"required":["app","key"],"additionalProperties":false}"#),
        ("scroll", "Scroll a window or coordinate.", r#"{"type":"object","properties":{"app":{"type":"string"},"window_id":{"type":"integer"},"dy":{"type":"integer"},"dx":{"type":"integer"},"repeat":{"type":"integer"}},"required":["app"],"additionalProperties":false}"#),
        ("launch_app", "Launch an application in the background without stealing focus.", r#"{"type":"object","properties":{"app":{"type":"string"}},"required":["app"],"additionalProperties":false}"#),
    ];

    let items: Vec<String> = all
        .into_iter()
        .filter(|(n, _, _)| !read_only_only || !is_mutating_tool(n))
        .map(|(n, desc, schema)| {
            format!(
                "{{\"name\":{},\"description\":{},\"inputSchema\":{}}}",
                json_escape(n),
                json_escape(desc),
                schema
            )
        })
        .collect();
    format!("[{}]", items.join(","))
}

fn push_opt_str(out: &mut Vec<String>, args: &JsonVal, key: &str, flag: &str) {
    if let Some(s) = args.get(key).and_then(|v| v.as_str()) {
        out.push(flag.to_string());
        out.push(s.to_string());
    }
}

fn push_opt_int(out: &mut Vec<String>, args: &JsonVal, key: &str, flag: &str) {
    if let Some(n) = args.get(key).and_then(|v| v.as_i64()) {
        out.push(flag.to_string());
        out.push(n.to_string());
    }
}

fn push_opt_bool(out: &mut Vec<String>, args: &JsonVal, key: &str, flag: &str) {
    if args.get(key).and_then(|v| v.as_bool()) == Some(true) {
        out.push(flag.to_string());
    }
}

fn dispatch_tool(name: &str, tool_args: &JsonVal, policy: &PinnedPolicy) -> (bool, String) {
    let _pool = AutoreleasePool::new();
    if policy.read_only && is_mutating_tool(name) {
        return (true, format!("{{\"ok\":false,\"safetyDecision\":\"blocked\",\"reason\":\"read_only_mode\",\"tool\":{}}}", json_escape(name)));
    }
    if !matches!(tool_args, JsonVal::Obj(_)) {
        return (true, "{\"ok\":false,\"error\":\"invalid_arguments\"}".to_string());
    }
    let subcmd = match name {
        "doctor" => "doctor",
        "status" => "status",
        "tree" => "tree",
        "capture" => "capture",
        "wait" => "wait",
        "click" => "click",
        "set_value" => "set-value",
        "action" => "action",
        "paste" => "paste",
        "key" => "key",
        "scroll" => "scroll",
        "launch_app" => "launch-app",
        other => return (true, format!("{{\"ok\":false,\"error\":\"unknown_tool\",\"tool\":{}}}", json_escape(other))),
    };

    let mut cli_args: Vec<String> = vec![subcmd.to_string()];
    push_opt_str(&mut cli_args, tool_args, "app", "--app");
    push_opt_int(&mut cli_args, tool_args, "window_id", "--window-id");
    push_opt_int(&mut cli_args, tool_args, "element_index", "--element-index");
    push_opt_int(&mut cli_args, tool_args, "max_elements", "--max-elements");
    push_opt_bool(&mut cli_args, tool_args, "all_spaces", "--all-spaces");
    push_opt_bool(&mut cli_args, tool_args, "diff", "--diff");
    push_opt_bool(&mut cli_args, tool_args, "full_tree", "--full-tree");
    push_opt_str(&mut cli_args, tool_args, "query", "--query");
    push_opt_str(&mut cli_args, tool_args, "role", "--role");
    push_opt_str(&mut cli_args, tool_args, "scope", "--scope");
    push_opt_str(&mut cli_args, tool_args, "region", "--region");
    push_opt_str(&mut cli_args, tool_args, "out", "--out");
    push_opt_bool(&mut cli_args, tool_args, "ocr", "--ocr");
    push_opt_bool(&mut cli_args, tool_args, "boxes", "--boxes");
    if let Some(ann) = tool_args.get("annotated").and_then(|v| v.as_str()) {
        cli_args.push(format!("--annotated={}", ann));
    }
    push_opt_int(&mut cli_args, tool_args, "max_marks", "--max-marks");
    push_opt_str(&mut cli_args, tool_args, "appear", "--appear");
    push_opt_str(&mut cli_args, tool_args, "disappear", "--disappear");
    push_opt_str(&mut cli_args, tool_args, "enabled", "--enabled");
    push_opt_str(&mut cli_args, tool_args, "window_title", "--window-title");
    push_opt_str(&mut cli_args, tool_args, "ocr_appear", "--ocr-appear");
    push_opt_str(&mut cli_args, tool_args, "ocr_disappear", "--ocr-disappear");
    if let Some(to_val) = tool_args.get("timeout") {
        match to_val.as_f64() {
            Some(to) if to.is_finite() && to > 0.0 => {
                cli_args.push("--timeout".to_string());
                cli_args.push(format!("{}", to));
            }
            _ => return (true, "{\"ok\":false,\"error\":\"invalid_timeout\"}".to_string()),
        }
    }
    push_opt_str(&mut cli_args, tool_args, "title", "--title");
    push_opt_str(&mut cli_args, tool_args, "ocr_text", "--ocr-text");
    push_opt_str(&mut cli_args, tool_args, "near_text", "--near-text");
    push_opt_int(&mut cli_args, tool_args, "dx", "--dx");
    push_opt_int(&mut cli_args, tool_args, "dy", "--dy");
    push_opt_str(&mut cli_args, tool_args, "within_box", "--within-box");
    push_opt_str(&mut cli_args, tool_args, "action", "--action");
    push_opt_bool(&mut cli_args, tool_args, "list_actions", "--list-actions");
    push_opt_str(&mut cli_args, tool_args, "key", "--key");
    push_opt_bool(&mut cli_args, tool_args, "cmd", "--cmd");
    push_opt_bool(&mut cli_args, tool_args, "shift", "--shift");
    push_opt_bool(&mut cli_args, tool_args, "opt", "--opt");
    push_opt_bool(&mut cli_args, tool_args, "ctrl", "--ctrl");
    push_opt_int(&mut cli_args, tool_args, "repeat", "--repeat");
    push_opt_bool(&mut cli_args, tool_args, "submit", "--submit");
    push_opt_bool(&mut cli_args, tool_args, "restore_clipboard", "--restore-clipboard");
    push_opt_bool(&mut cli_args, tool_args, "concealed", "--concealed");
    push_opt_str(&mut cli_args, tool_args, "safety_ack", "--safety-ack");

    let mut stdin_payload: Option<String> = None;
    if subcmd == "paste" {
        if let Some(t) = tool_args.get("text").and_then(|v| v.as_str()) {
            cli_args.push("--stdin".to_string());
            stdin_payload = Some(t.to_string());
        }
    } else if subcmd == "set-value" {
        if let Some(v) = tool_args.get("value").and_then(|v| v.as_str()) {
            cli_args.push("--stdin".to_string());
            stdin_payload = Some(v.to_string());
        }
    }

    // Server-Pinned Policy always appended last (cannot be downgraded by tool arguments)
    policy.append_cli_flags(&mut cli_args);
    cli_args.push("--json".to_string());

    let exe = match env::current_exe() {
        Ok(p) => p,
        Err(e) => return (true, format!("{{\"ok\":false,\"error\":{}}}", json_escape(&e.to_string()))),
    };

    let mut cmd = Command::new(exe);
    cmd.args(&cli_args).stdout(Stdio::piped()).stderr(Stdio::piped());
    if stdin_payload.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }

    let Ok(mut child) = cmd.spawn() else {
        return (true, "{\"ok\":false,\"error\":\"spawn_failed\"}".to_string());
    };
    if let Some(payload) = stdin_payload {
        if let Some(mut sin) = child.stdin.take() {
            let _ = sin.write_all(payload.as_bytes());
        }
    }
    match child.wait_with_output() {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let body = if !stdout.is_empty() { stdout } else if !stderr.is_empty() { stderr } else { format!("{{\"ok\":{}}}", out.status.success()) };
            (!out.status.success(), body)
        }
        Err(e) => (true, format!("{{\"ok\":false,\"error\":{}}}", json_escape(&e.to_string()))),
    }
}

pub fn run_mcp_stdio(args: &[String]) {
    let policy = PinnedPolicy::from_args(args);
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    let mut reader = io::BufReader::new(stdin.lock());
    let mut line = String::new();

    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break, // EOF
            Ok(_) => {}
            Err(_) => break,
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req = match parse_json(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err_resp = format!("{{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":{{\"code\":-32700,\"message\":{}}}}}", json_escape(&e));
                let _ = writeln!(stdout, "{}", err_resp);
                let _ = stdout.flush();
                continue;
            }
        };

        if let Some(resp) = handle_jsonrpc_request(&req, &policy) {
            let _ = writeln!(stdout, "{}", resp);
            let _ = stdout.flush();
        }
    }
}

fn handle_jsonrpc_request(req: &JsonVal, policy: &PinnedPolicy) -> Option<String> {
    if !matches!(req, JsonVal::Obj(_)) {
        return Some("{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":{\"code\":-32600,\"message\":\"Invalid Request\"}}".to_string());
    }
    let id_val = req.get("id");
    let method_val = req.get("method").and_then(|v| v.as_str());
    if id_val.is_none() || method_val == Some("notifications/initialized") {
        return None; // notification: no response
    }
    if let Some(id) = id_val {
        if !matches!(id, JsonVal::Num(_) | JsonVal::Str(_) | JsonVal::Null) {
            return Some("{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":{\"code\":-32600,\"message\":\"Invalid Request: id must be string, number, or null\"}}".to_string());
        }
    }
    let id_str = json_raw_id(id_val);
    let Some(method) = method_val else {
        return Some(format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{},\"error\":{{\"code\":-32600,\"message\":\"Invalid Request: missing method\"}}}}",
            id_str
        ));
    };

    let resp = match method {
        "initialize" => format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{{\"protocolVersion\":\"2024-11-05\",\"capabilities\":{{\"tools\":{{}}}},\"serverInfo\":{{\"name\":\"macaxctl\",\"version\":\"1.2.0\"}}}}}}",
            id_str
        ),
        "ping" => format!("{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{{}}}}", id_str),
        "tools/list" => format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{{\"tools\":{}}}}}",
            id_str,
            tools_schema_json(policy.read_only)
        ),
        "tools/call" => {
            let params = req.get("params");
            let tname = params.and_then(|p| p.get("name")).and_then(|v| v.as_str()).unwrap_or("");
            let empty_obj = JsonVal::Obj(Vec::new());
            let targs = params.and_then(|p| p.get("arguments")).unwrap_or(&empty_obj);
            let (is_err, text) = dispatch_tool(tname, targs, policy);
            format!(
                "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{{\"content\":[{{\"type\":\"text\",\"text\":{}}}],\"isError\":{}}}}}",
                id_str,
                json_escape(&text),
                is_err
            )
        }
        _ => format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{},\"error\":{{\"code\":-32601,\"message\":\"Method not found\"}}}}",
            id_str
        ),
    };
    Some(resp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pinned_policy_equals_and_space_forms() {
        let args: Vec<String> = vec![
            "--read-only",
            "--deny-bundle=com.apple.Safari",
            "--allow-bundle",
            "com.apple.TextEdit",
            "--deny-bundle",
            "--safety-guard",
            "--allow-bundle=com.google.Chrome",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let p = PinnedPolicy::from_args(&args);
        assert!(p.read_only);
        assert!(p.safety_guard);
        assert_eq!(p.deny_bundles, vec!["com.apple.Safari"]);
        assert_eq!(p.allow_bundles, vec!["com.apple.TextEdit", "com.google.Chrome"]);
    }

    #[test]
    fn test_read_only_blocks_mutating_tools_and_schema() {
        let schema = tools_schema_json(true);
        for mutating in ["click", "set_value", "action", "paste", "key", "scroll", "launch_app"] {
            assert!(!schema.contains(&format!("\"name\":\"{}\"", mutating)), "schema leaked {}", mutating);
        }
        let policy = PinnedPolicy::from_args(&["--read-only".to_string()]);
        let req = parse_json(r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"click","arguments":{"app":"Finder"}}}"#).unwrap();
        let resp = handle_jsonrpc_request(&req, &policy).expect("response expected");
        assert!(resp.contains("\"isError\":true"), "got: {}", resp);
        assert!(resp.contains("read_only_mode"), "got: {}", resp);
    }

    #[test]
    fn test_invalid_jsonrpc_request_and_arguments_rejected() {
        let policy = PinnedPolicy::from_args(&[]);
        let arr_req = parse_json("[1,2,3]").unwrap();
        let resp_arr = handle_jsonrpc_request(&arr_req, &policy).expect("error expected");
        assert!(resp_arr.contains("-32600"), "got: {}", resp_arr);

        let bad_id_req = parse_json(r#"{"jsonrpc":"2.0","id":[1],"method":"ping"}"#).unwrap();
        let resp_id = handle_jsonrpc_request(&bad_id_req, &policy).expect("error expected");
        assert!(resp_id.contains("-32600"), "got: {}", resp_id);

        let bad_args = parse_json(r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"doctor","arguments":"not_obj"}}"#).unwrap();
        let resp_args = handle_jsonrpc_request(&bad_args, &policy).expect("error expected");
        assert!(resp_args.contains("invalid_arguments"), "got: {}", resp_args);

        let bad_to = parse_json(r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"wait","arguments":{"app":"Finder","timeout":-1}}}"#).unwrap();
        let resp_to = handle_jsonrpc_request(&bad_to, &policy).expect("error expected");
        assert!(resp_to.contains("invalid_timeout"), "got: {}", resp_to);
    }

    #[test]
    fn test_initialize_ping_and_notification_handling() {
        let policy = PinnedPolicy::from_args(&["--read-only".to_string()]);
        let init = parse_json(r#"{"jsonrpc":"2.0","id":"abc","method":"initialize"}"#).unwrap();
        let resp_init = handle_jsonrpc_request(&init, &policy).unwrap();
        assert!(resp_init.contains("\"id\":\"abc\"") && resp_init.contains("protocolVersion"));

        let notif = parse_json(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).unwrap();
        assert!(handle_jsonrpc_request(&notif, &policy).is_none());
    }
}
