import ApplicationServices
import AppKit
import CoreGraphics
import Darwin
import Foundation
import ImageIO
import ScreenCaptureKit
import Vision

// MARK: - Exit Codes (0..4 preserved, >=10 new contracts)

enum ExitCode: Int32 {
    case ok = 0
    case error = 1
    case notFound = 2
    case captureOrPerm = 3
    case focusFailed = 4
    case lockTimeout = 11
    case userActive = 12
    case uncertain = 13
}

// MARK: - Data Models

struct WinInfo: Codable {
    let owner: String
    let pid: Int32
    let windowId: Int
    let title: String
    let layer: Int
    let x: Double
    let y: Double
    let width: Double
    let height: Double
}

struct AXItem: Codable {
    let depth: Int
    let role: String
    let title: String
    let desc: String
    let value: String
    let x: Int
    let y: Int
    let width: Int
    let height: Int
    let midX: Double
    let midY: Double
}

struct OCRBox: Codable {
    let text: String
    let confidence: Float
    let x: Int
    let y: Int
    let width: Int
    let height: Int
    let midX: Double
    let midY: Double
}

struct FocusSnapshot: Codable {
    let appPid: Int32
    let appBundlePath: String?
    let launchTimestamp: Double?
    let mouseX: Double
    let mouseY: Double
}

struct RestoreState: Codable {
    let pid: Int32
    let bundlePath: String?
    let mouseX: Double
    let mouseY: Double
    let createdAt: Double
}

// MARK: - CLI Flag & Focus Mode Helpers

enum FocusMode: String {
    case never
    case auto
    case always
}

func flagValue(_ args: [String], _ flag: String) -> String? {
    guard let idx = args.firstIndex(of: flag), idx + 1 < args.count else { return nil }
    return args[idx + 1]
}

func resolveFocusMode(_ args: [String], explicitMode: String? = nil) -> FocusMode {
    if args.contains("--no-activate") { return .never }
    if let fm = flagValue(args, "--focus"), let parsed = FocusMode(rawValue: fm.lowercased()) {
        return parsed
    }
    if explicitMode == "cgevent" { return .always }
    if explicitMode == "ax" { return .never }
    return .auto
}

// MARK: - Global Focus Restoration Guard (defer + signal + lock)

private let FOCUS_LOCK_PATH = "/tmp/macaxctl.focus.lock"
private let RESTORE_STATE_PATH = "/tmp/macaxctl.restore.json"

final class FocusSessionManager {
    static let shared = FocusSessionManager()

    private var lockFd: Int32 = -1
    private var savedApp: NSRunningApplication?
    private var savedWindow: AXUIElement?
    private var savedMouse: CGPoint?
    private var shouldRestoreFocus: Bool = false
    private var signalsInstalled: Bool = false

    private init() {}

    func acquireLock(timeoutSec: Double = 5.0) -> Bool {
        if lockFd >= 0 { return true }
        let fd = open(FOCUS_LOCK_PATH, O_CREAT | O_RDWR, 0o600)
        guard fd >= 0 else { return false }
        let deadline = Date().addingTimeInterval(timeoutSec)
        while Date() < deadline {
            if flock(fd, LOCK_EX | LOCK_NB) == 0 {
                lockFd = fd
                installSignalHandlers()
                healStaleRestoreIfNeeded()
                return true
            }
            Thread.sleep(forTimeInterval: 0.05)
        }
        close(fd)
        return false
    }

    func releaseLock() {
        if lockFd >= 0 {
            flock(lockFd, LOCK_UN)
            close(lockFd)
            lockFd = -1
        }
    }

    private func installSignalHandlers() {
        guard !signalsInstalled else { return }
        signalsInstalled = true
        let handler: @convention(c) (Int32) -> Void = { sig in
            FocusSessionManager.shared.restoreIfNeeded()
            FocusSessionManager.shared.releaseLock()
            _exit(128 + sig)
        }
        signal(SIGINT, handler)
        signal(SIGTERM, handler)
        signal(SIGHUP, handler)
    }

    private func healStaleRestoreIfNeeded() {
        guard let data = try? Data(contentsOf: URL(fileURLWithPath: RESTORE_STATE_PATH)),
              let st = try? JSONDecoder().decode(RestoreState.self, from: data) else {
            return
        }
        // Only heal fresh stale state (< 30s) left by a killed process.
        if Date().timeIntervalSince1970 - st.createdAt < 30.0 {
            if let app = NSRunningApplication(processIdentifier: st.pid), !app.isTerminated {
                app.activate(options: [])
            }
            CGWarpMouseCursorPosition(CGPoint(x: st.mouseX, y: st.mouseY))
            CGAssociateMouseAndMouseCursorPosition(boolean_t(1))
        }
        try? FileManager.default.removeItem(atPath: RESTORE_STATE_PATH)
    }

    func checkUserIdle(minIdleSec: Double = 0.8) -> Bool {
        let watchedTypes: [CGEventType] = [.keyDown, .mouseMoved, .leftMouseDown, .rightMouseDown, .scrollWheel]
        let minSince = watchedTypes.map {
            CGEventSource.secondsSinceLastEventType(.combinedSessionState, eventType: $0)
        }.min() ?? 999.0
        if minSince < minIdleSec { return false }

        let flags = CGEventSource.flagsState(.combinedSessionState)
        let activeMods: CGEventFlags = [.maskCommand, .maskShift, .maskAlternate, .maskControl]
        if !flags.intersection(activeMods).isEmpty { return false }
        return true
    }

    func beginFocusSteal(restoreOnEnd: Bool) {
        shouldRestoreFocus = restoreOnEnd
        savedMouse = CGEvent(source: nil)?.location
        if let front = NSWorkspace.shared.frontmostApplication, !front.isTerminated {
            savedApp = front
            let axFront = AXUIElementCreateApplication(front.processIdentifier)
            savedWindow = getAttr(axFront, kAXFocusedWindowAttribute) as! AXUIElement?
            let st = RestoreState(
                pid: front.processIdentifier,
                bundlePath: front.bundleURL?.path,
                mouseX: Double(savedMouse?.x ?? 0),
                mouseY: Double(savedMouse?.y ?? 0),
                createdAt: Date().timeIntervalSince1970
            )
            if let d = try? JSONEncoder().encode(st) {
                FileManager.default.createFile(atPath: RESTORE_STATE_PATH, contents: d, attributes: [.posixPermissions: 0o600])
            }
        }
    }

    @discardableResult
    func restoreIfNeeded() -> Bool {
        defer {
            try? FileManager.default.removeItem(atPath: RESTORE_STATE_PATH)
            savedApp = nil
            savedWindow = nil
            savedMouse = nil
            shouldRestoreFocus = false
        }
        guard shouldRestoreFocus else { return false }

        if let pt = savedMouse {
            CGWarpMouseCursorPosition(pt)
            CGAssociateMouseAndMouseCursorPosition(boolean_t(1))
        }
        if let app = savedApp, !app.isTerminated {
            app.activate(options: [])
            if let win = savedWindow {
                AXUIElementPerformAction(win, kAXRaiseAction as CFString)
            }
            Thread.sleep(forTimeInterval: 0.08)
            return true
        }
        return false
    }
}

// MARK: - AX & Window Introspection Helpers

func getAttr(_ el: AXUIElement, _ attr: String) -> AnyObject? {
    var v: AnyObject?
    let err = AXUIElementCopyAttributeValue(el, attr as CFString, &v)
    return err == .success ? v : nil
}

func getRect(_ el: AXUIElement) -> CGRect {
    var pt = CGPoint.zero
    var sz = CGSize.zero
    if let pVal = getAttr(el, kAXPositionAttribute) {
        AXValueGetValue(pVal as! AXValue, .cgPoint, &pt)
    }
    if let sVal = getAttr(el, kAXSizeAttribute) {
        AXValueGetValue(sVal as! AXValue, .cgSize, &sz)
    }
    return CGRect(origin: pt, size: sz)
}

func matchingApps(_ name: String) -> [NSRunningApplication] {
    let needle = name.lowercased()
    return NSWorkspace.shared.runningApplications.filter {
        guard !$0.isTerminated else { return false }
        let loc = ($0.localizedName ?? "").lowercased()
        let bid = ($0.bundleIdentifier ?? "").lowercased()
        return loc.contains(needle) || bid.contains(needle)
    }
}

func findApp(_ name: String) -> NSRunningApplication? {
    let needle = name.lowercased()
    let apps = matchingApps(name)
    let regular = apps.filter { $0.activationPolicy == .regular }
    return regular.first(where: { ($0.localizedName ?? "").lowercased() == needle })
        ?? regular.first
        ?? apps.first(where: { ($0.localizedName ?? "").lowercased() == needle })
        ?? apps.first
}

func enableWebAccessibility(_ axApp: AXUIElement) {
    AXUIElementSetAttributeValue(axApp, "AXEnhancedUserInterface" as CFString, kCFBooleanTrue)
    AXUIElementSetAttributeValue(axApp, "AXManualAccessibility" as CFString, kCFBooleanTrue)
}

func isBrowserApp(_ app: NSRunningApplication?, _ appName: String) -> Bool {
    let bid = (app?.bundleIdentifier ?? "").lowercased()
    let browserBids = [
        "com.google.chrome", "org.chromium.chromium", "com.apple.safari",
        "org.mozilla.firefox", "company.thebrowser.browser", "com.microsoft.edgemac",
        "com.brave.browser", "com.alex313031.thorium"
    ]
    if browserBids.contains(where: { bid.hasPrefix($0) }) { return true }
    let hay = [appName, app?.localizedName ?? ""].joined(separator: " ").lowercased()
    let nameTokens = ["chromium", "chrome", "thorium", "safari", "firefox", "microsoft edge", "brave browser"]
    if nameTokens.contains(where: { hay.contains($0) }) { return true }
    return hay.split(separator: " ").contains("arc")
}

func listVisibleWindows(appFilter: String?, onScreenOnly: Bool = true) -> [WinInfo] {
    let opts: CGWindowListOption = onScreenOnly
        ? [.optionOnScreenOnly, .excludeDesktopElements]
        : [.excludeDesktopElements]
    guard let list = CGWindowListCopyWindowInfo(opts, kCGNullWindowID) as? [[String: Any]] else {
        return []
    }
    let needle = appFilter?.lowercased()
    let matchedPids: Set<Int32> = appFilter.map { Set(matchingApps($0).map { $0.processIdentifier }) } ?? []
    var out: [WinInfo] = []
    for w in list {
        let owner = "\(w[kCGWindowOwnerName as String] ?? "")"
        let pid = (w[kCGWindowOwnerPID as String] as? NSNumber)?.int32Value ?? 0
        if let n = needle {
            let ownerHit = owner.lowercased().contains(n)
            let pidHit = matchedPids.contains(pid)
            if !ownerHit && !pidHit { continue }
        }
        let title = "\(w[kCGWindowName as String] ?? "")"
        let wid = (w[kCGWindowNumber as String] as? NSNumber)?.intValue ?? 0
        let layer = (w[kCGWindowLayer as String] as? NSNumber)?.intValue ?? 0
        let boundsDict = w[kCGWindowBounds as String] as? [String: Any] ?? [:]
        let x = (boundsDict["X"] as? NSNumber)?.doubleValue ?? 0
        let y = (boundsDict["Y"] as? NSNumber)?.doubleValue ?? 0
        let width = (boundsDict["Width"] as? NSNumber)?.doubleValue ?? 0
        let height = (boundsDict["Height"] as? NSNumber)?.doubleValue ?? 0
        out.append(WinInfo(owner: owner, pid: pid, windowId: wid, title: title, layer: layer, x: x, y: y, width: width, height: height))
    }
    return out
}

func visibleMainWindows(_ appFilter: String) -> [WinInfo] {
    listVisibleWindows(appFilter: appFilter, onScreenOnly: true).filter { $0.layer == 0 && $0.width >= 100 && $0.height >= 100 }
}

func defaultMinY(explicit: String?, app: NSRunningApplication?, appName: String, scope: String, winOriginY: Double? = nil) -> Double {
    if let explicit = explicit, let val = Double(explicit) {
        return val
    }
    if scope == "window" && isBrowserApp(app, appName) {
        // Compute relative to window top so multi-display offsets keep working while preserving y>=95 behavior near top.
        let topY = winOriginY ?? 0.0
        return max(95.0, topY + 70.0)
    }
    return 0.0
}

func hitTestTopWindowPid(x: Double, y: Double) -> Int32? {
    let pt = CGPoint(x: x, y: y)
    let opts = CGWindowListOption(arrayLiteral: .optionOnScreenOnly, .excludeDesktopElements)
    guard let list = CGWindowListCopyWindowInfo(opts, kCGNullWindowID) as? [[String: Any]] else {
        return nil
    }
    for w in list {
        let layer = (w[kCGWindowLayer as String] as? NSNumber)?.intValue ?? 0
        if layer != 0 { continue }
        let bd = w[kCGWindowBounds as String] as? [String: Any] ?? [:]
        let rx = (bd["X"] as? NSNumber)?.doubleValue ?? 0
        let ry = (bd["Y"] as? NSNumber)?.doubleValue ?? 0
        let rw = (bd["Width"] as? NSNumber)?.doubleValue ?? 0
        let rh = (bd["Height"] as? NSNumber)?.doubleValue ?? 0
        if rw < 5 || rh < 5 { continue }
        let rect = CGRect(x: rx, y: ry, width: rw, height: rh)
        if rect.contains(pt) {
            return (w[kCGWindowOwnerPID as String] as? NSNumber)?.int32Value
        }
    }
    return nil
}

// MARK: - Same-Space Single-Window Raise vs Cross-Space Activation

func activateTargetWindow(_ app: NSRunningApplication, _ axApp: AXUIElement, requireFrontmost: Bool = true) -> Bool {
    // Prefer gentle single-window activate() when window is already on current Space.
    let onCurrentSpace = !visibleMainWindows(app.localizedName ?? "").isEmpty
    app.activate(options: [])
    if let wins = getAttr(axApp, kAXWindowsAttribute) as? [AXUIElement], let w = wins.first {
        AXUIElementSetAttributeValue(w, kAXMainAttribute as CFString, kCFBooleanTrue)
        AXUIElementPerformAction(w, kAXRaiseAction as CFString)
    }

    let deadline1 = Date().addingTimeInterval(onCurrentSpace ? 0.5 : 0.2)
    while Date() < deadline1 {
        if NSWorkspace.shared.frontmostApplication?.processIdentifier == app.processIdentifier {
            return true
        }
        RunLoop.main.run(until: Date().addingTimeInterval(0.04))
    }

    // Fallback to openApplication only if needed (e.g., cross-Space activation).
    if let bUrl = app.bundleURL {
        let sem = DispatchSemaphore(value: 0)
        let cfg = NSWorkspace.OpenConfiguration()
        cfg.activates = true
        DispatchQueue.global(qos: .userInitiated).async {
            NSWorkspace.shared.openApplication(at: bUrl, configuration: cfg) { _, _ in
                sem.signal()
            }
        }
        _ = sem.wait(timeout: .now() + 2.0)
        app.activate(options: [])
        if let wins = getAttr(axApp, kAXWindowsAttribute) as? [AXUIElement], let w = wins.first {
            AXUIElementSetAttributeValue(w, kAXMainAttribute as CFString, kCFBooleanTrue)
            AXUIElementPerformAction(w, kAXRaiseAction as CFString)
        }
        let deadline2 = Date().addingTimeInterval(1.2)
        while Date() < deadline2 {
            if NSWorkspace.shared.frontmostApplication?.processIdentifier == app.processIdentifier {
                RunLoop.main.run(until: Date().addingTimeInterval(0.08))
                return true
            }
            RunLoop.main.run(until: Date().addingTimeInterval(0.05))
        }
    }

    let isFront = NSWorkspace.shared.frontmostApplication?.processIdentifier == app.processIdentifier
    if requireFrontmost && !isFront {
        fputs("ERROR: 目標 App '\(app.localizedName ?? "unknown")' 未取得前景焦點，拒絕送出 CGEvent\n", stderr)
    }
    return isFront
}

// MARK: - AX Tree Traversal & Verification Snapshot

func appendUnique(_ el: AXUIElement, to roots: inout [AXUIElement]) {
    if !roots.contains(where: { CFEqual($0, el) }) {
        roots.append(el)
    }
}

func collectRoots(_ axApp: AXUIElement, scope: String) -> [AXUIElement] {
    var roots: [AXUIElement] = []
    switch scope {
    case "menubar":
        if let mb = getAttr(axApp, kAXMenuBarAttribute) {
            appendUnique(mb as! AXUIElement, to: &roots)
        }
    case "all":
        if let fw = getAttr(axApp, kAXFocusedWindowAttribute) {
            appendUnique(fw as! AXUIElement, to: &roots)
        }
        if let wins = getAttr(axApp, kAXWindowsAttribute) as? [AXUIElement] {
            for w in wins { appendUnique(w, to: &roots) }
        }
        if let mb = getAttr(axApp, kAXMenuBarAttribute) {
            appendUnique(mb as! AXUIElement, to: &roots)
        }
        if roots.isEmpty { roots.append(axApp) }
    default:
        if let wins = getAttr(axApp, kAXWindowsAttribute) as? [AXUIElement], let w = wins.first {
            roots.append(w)
        } else {
            roots.append(axApp)
        }
    }
    return roots
}

func walkAX(
    _ el: AXUIElement,
    depth: Int,
    maxDepth: Int,
    roles: Set<String>?,
    query: String?,
    minY: Double,
    requireRect: Bool,
    out: inout [(AXUIElement, AXItem)]
) {
    if depth > maxDepth { return }
    let role = (getAttr(el, kAXRoleAttribute) as? String) ?? ""
    let title = (getAttr(el, kAXTitleAttribute) as? String) ?? ""
    let desc = (getAttr(el, kAXDescriptionAttribute) as? String) ?? ""
    let val = (getAttr(el, kAXValueAttribute) as? String) ?? ""
    let combined = [title, desc, val].joined(separator: " ").trimmingCharacters(in: .whitespacesAndNewlines)

    let roleMatched = roles == nil || roles!.contains(role)
    if roleMatched && !combined.isEmpty {
        let r = getRect(el)
        let hasGeom = r.size.width > 0 && r.size.height > 0
        let passGeom = !requireRect || (Double(r.origin.y) >= minY && hasGeom)
        if passGeom {
            let matchQ = query == nil || combined.lowercased().contains(query!.lowercased())
            if matchQ {
                let item = AXItem(
                    depth: depth,
                    role: role,
                    title: title,
                    desc: desc,
                    value: String(val.prefix(240)),
                    x: Int(r.origin.x),
                    y: Int(r.origin.y),
                    width: Int(r.size.width),
                    height: Int(r.size.height),
                    midX: Double(r.midX),
                    midY: Double(r.midY)
                )
                out.append((el, item))
            }
        }
    }

    if let children = getAttr(el, kAXChildrenAttribute) as? [AXUIElement] {
        for c in children {
            walkAX(c, depth: depth + 1, maxDepth: maxDepth, roles: roles, query: query, minY: minY, requireRect: requireRect, out: &out)
        }
    }
}

struct UIStateSignature: Equatable {
    let winTitle: String
    let elemValue: String
    let elemEnabled: Bool?
    let elemFocused: Bool?
    let itemCount: Int
    let textDigest: Int
}

func captureSignature(axApp: AXUIElement, scope: String, element: AXUIElement?) -> UIStateSignature {
    let winTitle: String = {
        if let wins = getAttr(axApp, kAXWindowsAttribute) as? [AXUIElement], let w = wins.first {
            return (getAttr(w, kAXTitleAttribute) as? String) ?? ""
        }
        return ""
    }()
    let elemVal = element.flatMap { getAttr($0, kAXValueAttribute) as? String } ?? ""
    let elemEn = element.flatMap { getAttr($0, kAXEnabledAttribute) as? Bool }
    let elemFoc = element.flatMap { getAttr($0, kAXFocusedAttribute) as? Bool }

    var items: [(AXUIElement, AXItem)] = []
    let watchRoles: Set<String> = ["AXButton", "AXLink", "AXStaticText", "AXTextField", "AXTextArea", "AXSheet"]
    for root in collectRoots(axApp, scope: scope) {
        walkAX(root, depth: 0, maxDepth: 24, roles: watchRoles, query: nil, minY: 0, requireRect: false, out: &items)
    }
    var hasher = Hasher()
    for (_, it) in items.prefix(80) {
        hasher.combine(it.role)
        hasher.combine(it.title)
        hasher.combine(it.value)
    }
    return UIStateSignature(
        winTitle: winTitle,
        elemValue: elemVal,
        elemEnabled: elemEn,
        elemFocused: elemFoc,
        itemCount: items.count,
        textDigest: hasher.finalize()
    )
}

func matchField(_ item: AXItem, target: String, contains: Bool) -> Bool {
    let fields = [item.title, item.desc, item.value]
    if contains {
        let lower = target.lowercased()
        return fields.contains { $0.lowercased().contains(lower) }
    }
    return fields.contains { $0 == target }
}

func elementStillPresent(
    axApp: AXUIElement,
    scope: String,
    roles: Set<String>,
    targetText: String,
    contains: Bool,
    minY: Double,
    requireRect: Bool
) -> Bool {
    var found: [(AXUIElement, AXItem)] = []
    for root in collectRoots(axApp, scope: scope) {
        walkAX(root, depth: 0, maxDepth: 38, roles: roles, query: nil, minY: minY, requireRect: requireRect, out: &found)
    }
    return found.contains { (_, it) in matchField(it, target: targetText, contains: contains) }
}

func waitForStateChange(
    before: UIStateSignature,
    axApp: AXUIElement,
    scope: String,
    element: AXUIElement?,
    roles: Set<String>,
    targetText: String,
    contains: Bool,
    minY: Double,
    requireRect: Bool,
    expectAppear: String?,
    expectDisappear: String?,
    timeoutSec: Double = 0.65
) -> (changed: Bool, disappeared: Bool) {
    let deadline = Date().addingTimeInterval(timeoutSec)
    while Date() < deadline {
        Thread.sleep(forTimeInterval: 0.08)
        let nowSig = captureSignature(axApp: axApp, scope: scope, element: element)
        if let appTxt = expectAppear {
            var tmp: [(AXUIElement, AXItem)] = []
            for r in collectRoots(axApp, scope: scope) {
                walkAX(r, depth: 0, maxDepth: 38, roles: nil, query: appTxt, minY: 0, requireRect: false, out: &tmp)
            }
            if !tmp.isEmpty { return (true, false) }
        }
        if let disTxt = expectDisappear {
            var tmp: [(AXUIElement, AXItem)] = []
            for r in collectRoots(axApp, scope: scope) {
                walkAX(r, depth: 0, maxDepth: 38, roles: nil, query: disTxt, minY: 0, requireRect: false, out: &tmp)
            }
            if tmp.isEmpty { return (true, true) }
        }
        if !elementStillPresent(axApp: axApp, scope: scope, roles: roles, targetText: targetText, contains: contains, minY: minY, requireRect: requireRect) {
            return (true, true)
        }
        if nowSig != before {
            return (true, false)
        }
    }
    return (false, false)
}

// MARK: - Low-Level CGEvent (HID + Background postToPid)

func clickPoint(x: Double, y: Double) {
    let pt = CGPoint(x: x, y: y)
    let src = CGEventSource(stateID: .privateState)
    src?.localEventsSuppressionInterval = 0.0
    let move = CGEvent(mouseEventSource: src, mouseType: .mouseMoved, mouseCursorPosition: pt, mouseButton: .left)
    let down = CGEvent(mouseEventSource: src, mouseType: .leftMouseDown, mouseCursorPosition: pt, mouseButton: .left)
    let up = CGEvent(mouseEventSource: src, mouseType: .leftMouseUp, mouseCursorPosition: pt, mouseButton: .left)
    move?.post(tap: .cghidEventTap)
    Thread.sleep(forTimeInterval: 0.025)
    down?.post(tap: .cghidEventTap)
    Thread.sleep(forTimeInterval: 0.025)
    up?.post(tap: .cghidEventTap)
}

func postMouseClickToPid(pid: Int32, x: Double, y: Double) -> Bool {
    let pt = CGPoint(x: x, y: y)
    guard let src = CGEventSource(stateID: .privateState) else { return false }
    src.localEventsSuppressionInterval = 0.0
    guard let down = CGEvent(mouseEventSource: src, mouseType: .leftMouseDown, mouseCursorPosition: pt, mouseButton: .left),
          let up = CGEvent(mouseEventSource: src, mouseType: .leftMouseUp, mouseCursorPosition: pt, mouseButton: .left) else {
        return false
    }
    down.postToPid(pid)
    Thread.sleep(forTimeInterval: 0.025)
    up.postToPid(pid)
    return true
}

func keyCode(for name: String) -> CGKeyCode? {
    let map: [String: CGKeyCode] = [
        "a": 0, "s": 1, "d": 2, "f": 3, "h": 4, "g": 5, "z": 6, "x": 7, "c": 8, "v": 9,
        "b": 11, "q": 12, "w": 13, "e": 14, "r": 15, "y": 16, "t": 17,
        "1": 18, "2": 19, "3": 20, "4": 21, "6": 22, "5": 23, "9": 25, "7": 26, "8": 28, "0": 29,
        "o": 31, "u": 32, "i": 34, "p": 35,
        "enter": 36, "return": 36, "l": 37, "j": 38, "k": 40, "n": 45, "m": 46,
        "tab": 48, "space": 49, "backspace": 51, "delete": 51, "esc": 53, "escape": 53,
        "left": 123, "right": 124, "down": 125, "up": 126
    ]
    return map[name.lowercased()]
}

func sendKey(_ code: CGKeyCode, flags: CGEventFlags = [], toPid: Int32? = nil) {
    let src = CGEventSource(stateID: .privateState)
    src?.localEventsSuppressionInterval = 0.0
    let kd = CGEvent(keyboardEventSource: src, virtualKey: code, keyDown: true)
    let ku = CGEvent(keyboardEventSource: src, virtualKey: code, keyDown: false)
    kd?.flags = flags
    ku?.flags = flags
    if let pid = toPid {
        kd?.postToPid(pid)
        Thread.sleep(forTimeInterval: 0.03)
        ku?.postToPid(pid)
    } else {
        kd?.post(tap: .cghidEventTap)
        Thread.sleep(forTimeInterval: 0.03)
        ku?.post(tap: .cghidEventTap)
    }
}

func modifierFlags(from args: [String]) -> CGEventFlags {
    var flags: CGEventFlags = []
    if args.contains("--cmd") { flags.insert(.maskCommand) }
    if args.contains("--shift") { flags.insert(.maskShift) }
    if args.contains("--opt") || args.contains("--alt") { flags.insert(.maskAlternate) }
    if args.contains("--ctrl") { flags.insert(.maskControl) }
    return flags
}

// MARK: - Full Multi-Type Pasteboard Backup/Restore

struct PasteboardSnapshot {
    let items: [[(String, Data)]]
    let changeCountAfterWrite: Int
}

func backupPasteboard() -> [[(String, Data)]] {
    let pb = NSPasteboard.general
    var saved: [[(String, Data)]] = []
    for item in pb.pasteboardItems ?? [] {
        var pairs: [(String, Data)] = []
        for t in item.types {
            if let d = item.data(forType: t) {
                pairs.append((t.rawValue, d))
            }
        }
        if !pairs.isEmpty { saved.append(pairs) }
    }
    return saved
}

func writePasteboardText(_ text: String, concealed: Bool = false) -> Int {
    let pb = NSPasteboard.general
    pb.clearContents()
    let item = NSPasteboardItem()
    item.setString(text, forType: .string)
    if concealed {
        item.setData(Data(), forType: NSPasteboard.PasteboardType("org.nspasteboard.ConcealedType"))
    }
    pb.writeObjects([item])
    return pb.changeCount
}

func restorePasteboard(_ saved: [[(String, Data)]], expectedChangeCount: Int) {
    let pb = NSPasteboard.general
    // Do not clobber if user copied something new in the meantime.
    guard pb.changeCount == expectedChangeCount else { return }
    pb.clearContents()
    if saved.isEmpty { return }
    let items: [NSPasteboardItem] = saved.map { pairs in
        let it = NSPasteboardItem()
        for (rawType, data) in pairs {
            it.setData(data, forType: NSPasteboard.PasteboardType(rawType))
        }
        return it
    }
    pb.writeObjects(items)
}

// MARK: - ScreenCaptureKit (Zero-Focus Occlusion-Proof) + screencapture Fallback

func sampleImageIsNonBlank(_ cgImage: CGImage) -> Bool {
    let w = cgImage.width
    let h = cgImage.height
    if w < 16 || h < 16 { return false }
    guard let ctx = CGContext(
        data: nil,
        width: 16,
        height: 16,
        bitsPerComponent: 8,
        bytesPerRow: 64,
        space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
    ) else { return true }
    ctx.interpolationQuality = .low
    ctx.draw(cgImage, in: CGRect(x: 0, y: 0, width: 16, height: 16))
    guard let ptr = ctx.data else { return true }
    let buf = ptr.bindMemory(to: UInt8.self, capacity: 16 * 64)
    var minSum = 999999
    var maxSum = 0
    var alphaCount = 0
    for i in stride(from: 0, to: 16 * 64, by: 4) {
        let a = Int(buf[i + 3])
        if a > 10 { alphaCount += 1 }
        let lum = Int(buf[i]) + Int(buf[i + 1]) + Int(buf[i + 2])
        if lum < minSum { minSum = lum }
        if lum > maxSum { maxSum = lum }
    }
    return alphaCount > 4 && (maxSum - minSum > 6 || maxSum > 20)
}

@available(macOS 14.0, *)
func captureWithSCK(windowId: Int, outPath: String, timeoutSec: Double = 3.0) -> Bool {
    guard CGPreflightScreenCaptureAccess() else { return false }
    final class SCKBox: @unchecked Sendable {
        private let lock = NSLock()
        private var _done = false
        private var _ok = false
        var done: Bool {
            get { lock.withLock { _done } }
            set { lock.withLock { _done = newValue } }
        }
        var ok: Bool {
            get { lock.withLock { _ok } }
            set { lock.withLock { _ok = newValue } }
        }
    }
    let box = SCKBox()

    Task.detached(priority: .userInitiated) {
        defer { box.done = true }
        do {
            let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
            guard let scWin = content.windows.first(where: { Int($0.windowID) == windowId }) else {
                return
            }
            let filter = SCContentFilter(desktopIndependentWindow: scWin)
            let cfg = SCStreamConfiguration()
            let scale = Double(filter.pointPixelScale)
            cfg.width = max(1, Int((Double(scWin.frame.width) * scale).rounded()))
            cfg.height = max(1, Int((Double(scWin.frame.height) * scale).rounded()))
            cfg.scalesToFit = false
            cfg.showsCursor = false

            let cgImg = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: cfg)
            guard sampleImageIsNonBlank(cgImg) else { return }

            let url = URL(fileURLWithPath: outPath) as CFURL
            guard let dest = CGImageDestinationCreateWithURL(url, "public.png" as CFString, 1, nil) else { return }
            CGImageDestinationAddImage(dest, cgImg, nil)
            if CGImageDestinationFinalize(dest) {
                try? FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: outPath)
                box.ok = true
            }
        } catch {
            box.ok = false
        }
    }

    let deadline = Date().addingTimeInterval(timeoutSec)
    while !box.done && Date() < deadline {
        RunLoop.main.run(until: Date().addingTimeInterval(0.015))
    }
    return box.ok
}

func captureImage(win: WinInfo?, boundsMode: Bool, fullMode: Bool, outPath: String) -> (ok: Bool, method: String) {
    if !fullMode && !boundsMode, let w = win {
        if #available(macOS 14.0, *) {
            if captureWithSCK(windowId: w.windowId, outPath: outPath, timeoutSec: 3.0) {
                return (true, "sck")
            }
        }
    }

    let capProc = Process()
    capProc.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
    if fullMode || win == nil {
        capProc.arguments = ["-x", outPath]
    } else if boundsMode, let w = win {
        let rectArg = "\(Int(w.x)),\(Int(w.y)),\(Int(w.width)),\(Int(w.height))"
        capProc.arguments = ["-x", "-R", rectArg, outPath]
    } else if let w = win {
        capProc.arguments = ["-x", "-l", String(w.windowId), outPath]
    }
    do {
        try capProc.run()
        capProc.waitUntilExit()
        if capProc.terminationStatus == 0 {
            try? FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: outPath)
            return (true, "screencapture")
        }
        return (false, "screencapture_failed")
    } catch {
        return (false, "screencapture_error")
    }
}

// MARK: - Vision OCR (Native In-Process)

func recognizeOCRBoxes(imagePath: String, frame: CGRect) -> (String, [OCRBox]) {
    let url = URL(fileURLWithPath: imagePath)
    guard let src = CGImageSourceCreateWithURL(url as CFURL, nil),
          let cgImg = CGImageSourceCreateImageAtIndex(src, 0, nil) else {
        return ("", [])
    }

    var textLines: [String] = []
    var boxes: [OCRBox] = []
    let request = VNRecognizeTextRequest { req, _ in
        guard let obs = req.results as? [VNRecognizedTextObservation] else { return }
        for ob in obs {
            guard let top = ob.topCandidates(1).first else { continue }
            let bb = ob.boundingBox
            let sx = frame.origin.x + bb.origin.x * frame.width
            let sy = frame.origin.y + (1.0 - bb.origin.y - bb.size.height) * frame.height
            let sw = bb.size.width * frame.width
            let sh = bb.size.height * frame.height
            textLines.append(top.string)
            boxes.append(OCRBox(
                text: top.string,
                confidence: top.confidence,
                x: Int(sx.rounded()),
                y: Int(sy.rounded()),
                width: Int(sw.rounded()),
                height: Int(sh.rounded()),
                midX: sx + sw / 2.0,
                midY: sy + sh / 2.0
            ))
        }
    }
    request.recognitionLevel = .accurate
    request.usesLanguageCorrection = true
    request.recognitionLanguages = ["zh-Hant", "zh-Hans", "en-US", "ja-JP"]

    let handler = VNImageRequestHandler(cgImage: cgImg, options: [:])
    try? handler.perform([request])
    return (textLines.joined(separator: "\n"), boxes)
}

func runOCRTextOnly(imagePath: String, frame: CGRect) -> String {
    let (txt, _) = recognizeOCRBoxes(imagePath: imagePath, frame: frame)
    if !txt.isEmpty { return txt }
    let ocrBin = "/Users/namobuddha/.local/bin/macos-ocr"
    guard FileManager.default.isExecutableFile(atPath: ocrBin) else { return "" }
    let proc = Process()
    proc.executableURL = URL(fileURLWithPath: ocrBin)
    proc.arguments = [imagePath]
    let pipe = Pipe()
    proc.standardOutput = pipe
    try? proc.run()
    proc.waitUntilExit()
    let data = pipe.fileHandleForReading.readDataToEndOfFile()
    return String(data: data, encoding: .utf8) ?? ""
}

func targetFrame(win: WinInfo?, fullMode: Bool) -> CGRect {
    if fullMode || win == nil {
        return CGDisplayBounds(CGMainDisplayID())
    }
    let w = win!
    return CGRect(x: w.x, y: w.y, width: w.width, height: w.height)
}

// MARK: - String & Selection Helpers

func normalizeEllipsis(_ s: String) -> String {
    s.trimmingCharacters(in: .whitespacesAndNewlines)
        .replacingOccurrences(of: "…", with: "...")
        .replacingOccurrences(of: "⋯", with: "...")
}

func stripEllipsis(_ s: String) -> String {
    var out = normalizeEllipsis(s)
    while out.hasSuffix(".") { out.removeLast() }
    return out.trimmingCharacters(in: .whitespacesAndNewlines)
}

func selectMatch<T>(_ matches: [T], args: [String]) -> T? {
    if matches.isEmpty { return nil }
    if args.contains("--last") { return matches.last }
    if let idxStr = flagValue(args, "--index"), let idx = Int(idxStr) {
        return (idx >= 0 && idx < matches.count) ? matches[idx] : nil
    }
    return matches.first
}

func emitJSON<T: Encodable>(_ value: T) {
    let enc = JSONEncoder()
    enc.outputFormatting = [.prettyPrinted]
    if let d = try? enc.encode(value), let s = String(data: d, encoding: .utf8) {
        print(s)
    }
}

func emitCompactJSON<T: Encodable>(_ value: T) {
    let enc = JSONEncoder()
    if let d = try? enc.encode(value), let s = String(data: d, encoding: .utf8) {
        print(s)
    }
}

func printUsage() {
    print("""
macaxctl — macOS x86 本地 Zero-Focus 優先 + 瞬間奪焦歸還雙軌自動化工具 (零遠端 LLM)
用法:
  macaxctl status [--app <AppName>] [--all-spaces] [--json]
  macaxctl tree --app <AppName> [--role AXButton,AXLink,AXStaticText,AXTextField] [--query <text>] [--min-y <px>] [--max-depth <n>] [--scope window|all|menubar] [--activate] [--json]
  macaxctl click (--app <AppName> (--title <text> | --ocr-text <text>) [--contains] [--last] [--index <n>] [--role AXButton,AXLink] [--mode auto|ax|cgevent] [--focus auto|never|always] [--no-restore-focus] [--no-auto-fallback] [--force-focus] [--fallback-ocr] [--expect-appear <t>] [--expect-disappear <t>] [--min-y <px>] [--scope window|all|menubar] | --x <x> --y <y> [--app <AppName>] [--no-restore-focus] [--force-focus]) [--json]
  macaxctl key --app <AppName> --key <r|enter|esc|...> [--cmd] [--shift] [--opt] [--ctrl] [--focus auto|never|always] [--no-restore-focus] [--force-focus] [--json]
  macaxctl paste --app <AppName> (--text <str> | --stdin) [--title <inputTitle> [--contains] [--last] [--role AXTextArea,AXTextField,AXButton] | --x <x> --y <y>] [--submit] [--restore-clipboard] [--concealed] [--focus auto|never|always] [--no-restore-focus] [--force-focus] [--json]
  macaxctl menu --app <AppName> --path "選單>項目" [--delimiter ">"] [--focus auto|never|always] [--no-restore-focus] [--json]
  macaxctl wait --app <AppName> (--appear <text> | --disappear <text>) [--role AXButton,AXStaticText,AXLink,AXTextField,AXTextArea] [--scope window|all] [--contains] [--auto-press "一律允許,允許"] [--timeout 45] [--interval 2] [--tail 25] [--capture-out <pngPath>] [--activate] [--json]
  macaxctl capture --app <AppName> [--out <pngPath>] [--ocr] [--boxes] [--bounds | --full] [--activate] [--json]
""")
}

// MARK: - Main Command Dispatch

let args = Array(CommandLine.arguments.dropFirst())
guard let cmd = args.first, cmd != "-h", cmd != "--help" else {
    printUsage()
    exit(ExitCode.ok.rawValue)
}

let asJson = args.contains("--json")
let restoreFocusFlag = !args.contains("--no-restore-focus")
let forceFocus = args.contains("--force-focus")
let noAutoFallback = args.contains("--no-auto-fallback")
let explicitActivate = args.contains("--activate")

func prepareFocusSteal(app: NSRunningApplication, axApp: AXUIElement, requireFrontmost: Bool = true) -> ExitCode? {
    guard FocusSessionManager.shared.acquireLock(timeoutSec: 5.0) else {
        fputs("ERROR: 等待焦點互斥鎖逾時\n", stderr)
        return .lockTimeout
    }
    if !forceFocus && !FocusSessionManager.shared.checkUserIdle(minIdleSec: 0.8) {
        FocusSessionManager.shared.releaseLock()
        fputs("ERROR: 偵測到使用者正在輸入或操作滑鼠，主動避讓不搶焦點\n", stderr)
        return .userActive
    }
    FocusSessionManager.shared.beginFocusSteal(restoreOnEnd: restoreFocusFlag)
    if !activateTargetWindow(app, axApp, requireFrontmost: requireFrontmost) {
        _ = FocusSessionManager.shared.restoreIfNeeded()
        FocusSessionManager.shared.releaseLock()
        return .focusFailed
    }
    return nil
}

func finishFocusSteal() -> Bool {
    Thread.sleep(forTimeInterval: 0.08)
    let restored = FocusSessionManager.shared.restoreIfNeeded()
    FocusSessionManager.shared.releaseLock()
    return restored
}

switch cmd {
case "status":
    let trusted = AXIsProcessTrusted()
    let appFilter = flagValue(args, "--app")
    let allSpaces = args.contains("--all-spaces")
    let wins = listVisibleWindows(appFilter: appFilter, onScreenOnly: !allSpaces)
    if asJson {
        struct StatusOut: Codable { let axTrusted: Bool; let windows: [WinInfo] }
        emitJSON(StatusOut(axTrusted: trusted, windows: wins))
    } else {
        print("AXIsProcessTrusted: \(trusted)")
        for w in wins {
            print("WIN id=\(w.windowId) pid=\(w.pid) layer=\(w.layer) owner=\"\(w.owner)\" title=\"\(w.title)\" rect=(\(Int(w.x)),\(Int(w.y)),\(Int(w.width)),\(Int(w.height)))")
        }
    }

case "tree":
    // Read-only introspection: zero focus-steal by default unless --activate is explicitly passed.
    guard let appName = flagValue(args, "--app"), let app = findApp(appName) else {
        fputs("ERROR: --app 必填或找不到運行中的目標 App\n", stderr)
        exit(ExitCode.error.rawValue)
    }
    let axApp = AXUIElementCreateApplication(app.processIdentifier)
    enableWebAccessibility(axApp)
    if explicitActivate && !args.contains("--no-activate") {
        _ = activateTargetWindow(app, axApp, requireFrontmost: false)
    } else {
        Thread.sleep(forTimeInterval: 0.15)
    }

    let scope = flagValue(args, "--scope") ?? "window"
    let roleStr = flagValue(args, "--role") ?? "AXButton,AXLink,AXStaticText,AXTextField"
    let roles = Set(roleStr.split(separator: ",").map { String($0).trimmingCharacters(in: .whitespaces) })
    let query = flagValue(args, "--query")
    let topWin = visibleMainWindows(appName).first
    let minY = defaultMinY(explicit: flagValue(args, "--min-y"), app: app, appName: appName, scope: scope, winOriginY: topWin?.y)
    let maxDepth = Int(flagValue(args, "--max-depth") ?? "38") ?? 38
    let requireRect = scope != "menubar"

    var found: [(AXUIElement, AXItem)] = []
    for root in collectRoots(axApp, scope: scope) {
        walkAX(root, depth: 0, maxDepth: maxDepth, roles: roles, query: query, minY: minY, requireRect: requireRect, out: &found)
    }
    let items = found.map { $0.1 }
    if asJson {
        emitJSON(items)
    } else {
        for it in items {
            print("d=\(it.depth) \(it.role) title=\(it.title) desc=\(it.desc) val=\(it.value) rect=(\(it.x),\(it.y),\(it.width),\(it.height)) mid=(\(it.midX),\(it.midY))")
        }
    }

case "click":
    if let xs = flagValue(args, "--x"), let ys = flagValue(args, "--y"),
       let x = Double(xs), let y = Double(ys) {
        let focusMode = resolveFocusMode(args, explicitMode: "cgevent")
        if focusMode == .never {
            if let appName = flagValue(args, "--app"), let app = findApp(appName) {
                let ok = postMouseClickToPid(pid: app.processIdentifier, x: x, y: y)
                print("{\"ok\":\(ok),\"method\":\"postToPid\",\"x\":\(x),\"y\":\(y),\"focusRestored\":false}")
                exit(ok ? ExitCode.ok.rawValue : ExitCode.focusFailed.rawValue)
            }
            fputs("ERROR: --no-activate/--focus never 下禁止純全域座標點擊\n", stderr)
            exit(ExitCode.focusFailed.rawValue)
        }
        var restored = false
        if let appName = flagValue(args, "--app"), let app = findApp(appName) {
            let axApp = AXUIElementCreateApplication(app.processIdentifier)
            if let err = prepareFocusSteal(app: app, axApp: axApp, requireFrontmost: true) {
                exit(err.rawValue)
            }
            if let hitPid = hitTestTopWindowPid(x: x, y: y), hitPid != app.processIdentifier {
                _ = finishFocusSteal()
                fputs("ERROR: 座標 (\(x),\(y)) 最上層視窗屬於 PID=\(hitPid) 而非目標 PID=\(app.processIdentifier)，中止點擊\n", stderr)
                exit(ExitCode.focusFailed.rawValue)
            }
            clickPoint(x: x, y: y)
            restored = finishFocusSteal()
        } else {
            clickPoint(x: x, y: y)
        }
        print("{\"ok\":true,\"method\":\"cgevent\",\"x\":\(x),\"y\":\(y),\"focusRestored\":\(restored)}")
        exit(ExitCode.ok.rawValue)
    }

    let ocrOnlyTarget = flagValue(args, "--ocr-text")
    let titleTarget = flagValue(args, "--title") ?? ocrOnlyTarget
    guard let appName = flagValue(args, "--app"), let targetText = titleTarget,
          let app = findApp(appName) else {
        fputs("ERROR: 需要 (--app + --title/--ocr-text) 或 (--x + --y)\n", stderr)
        exit(ExitCode.error.rawValue)
    }
    let axApp = AXUIElementCreateApplication(app.processIdentifier)
    enableWebAccessibility(axApp)

    let clickMode = flagValue(args, "--mode") ?? "auto"
    let focusMode = resolveFocusMode(args, explicitMode: clickMode)
    let scope = flagValue(args, "--scope") ?? "window"
    let topWin = visibleMainWindows(appName).first
    let minY = defaultMinY(explicit: flagValue(args, "--min-y"), app: app, appName: appName, scope: scope, winOriginY: topWin?.y)
    let containsMatch = args.contains("--contains")
    let fallbackOCR = args.contains("--fallback-ocr") || ocrOnlyTarget != nil
    let expectAppear = flagValue(args, "--expect-appear")
    let expectDisappear = flagValue(args, "--expect-disappear")

    struct ClickResultOut: Codable {
        let ok: Bool
        let method: String
        let verified: String
        let focusRestored: Bool
        let clicked: AXItem?
    }
    struct OCRClickResultOut: Codable {
        let ok: Bool
        let mode: String
        let method: String
        let focusRestored: Bool
        let clicked: OCRBox
    }

    if ocrOnlyTarget == nil {
        let roleStr = flagValue(args, "--role") ?? "AXButton,AXLink"
        let roles = Set(roleStr.split(separator: ",").map { String($0).trimmingCharacters(in: .whitespaces) })
        let requireRect = (scope != "menubar")

        var found: [(AXUIElement, AXItem)] = []
        for root in collectRoots(axApp, scope: scope) {
            walkAX(root, depth: 0, maxDepth: 38, roles: roles, query: nil, minY: minY, requireRect: requireRect, out: &found)
        }
        // Retry briefly once if WebAX tree is still initializing lazily.
        if found.isEmpty && isBrowserApp(app, appName) {
            Thread.sleep(forTimeInterval: 0.25)
            for root in collectRoots(axApp, scope: scope) {
                walkAX(root, depth: 0, maxDepth: 38, roles: roles, query: nil, minY: minY, requireRect: requireRect, out: &found)
            }
        }

        let matches = found.filter { (_, it) in matchField(it, target: targetText, contains: containsMatch) }
        if let target = selectMatch(matches, args: args) {
            let (el, item) = target

            // Stage L0: Background AXPress (unless --focus always or --mode cgevent)
            if focusMode != .always && clickMode != "cgevent" {
                let beforeSig = captureSignature(axApp: axApp, scope: scope, element: el)
                let axErr = AXUIElementPerformAction(el, kAXPressAction as CFString)
                if axErr == .success {
                    let (changed, disappeared) = waitForStateChange(
                        before: beforeSig,
                        axApp: axApp,
                        scope: scope,
                        element: el,
                        roles: roles,
                        targetText: targetText,
                        contains: containsMatch,
                        minY: minY,
                        requireRect: requireRect,
                        expectAppear: expectAppear,
                        expectDisappear: expectDisappear
                    )
                    if changed || disappeared || clickMode == "ax" || item.role == "AXMenuItem" || item.role == "AXMenuBarItem" {
                        let verifiedStr = (changed || disappeared) ? "true" : "ax_accepted"
                        emitCompactJSON(ClickResultOut(ok: true, method: "axpress", verified: verifiedStr, focusRestored: false, clicked: item))
                        exit(ExitCode.ok.rawValue)
                    }
                    // AXPress returned success without observable change and target still exists.
                    if noAutoFallback {
                        fputs("ERROR: AXPress 無可觀測變化且 --no-auto-fallback 已啟用\n", stderr)
                        exit(ExitCode.uncertain.rawValue)
                    }
                    if focusMode == .never {
                        fputs("ERROR: --focus never 下 AXPress 無變化，禁止奪焦 fallback\n", stderr)
                        exit(ExitCode.focusFailed.rawValue)
                    }
                } else if clickMode == "ax" || focusMode == .never {
                    fputs("ERROR: AXPress 失敗 (code=\(axErr.rawValue)) for '\(targetText)'\n", stderr)
                    exit(ExitCode.notFound.rawValue)
                }
            }

            // Re-verify before L2 focus steal so we never double-click an already-acted button.
            if !elementStillPresent(axApp: axApp, scope: scope, roles: roles, targetText: targetText, contains: containsMatch, minY: minY, requireRect: requireRect) {
                emitCompactJSON(ClickResultOut(ok: true, method: "axpress_delayed", verified: "true", focusRestored: false, clicked: item))
                exit(ExitCode.ok.rawValue)
            }

            // Stage L2: Momentary Focus-Steal + CGEvent Click + Immediate Restore
            guard item.width > 0 && item.height > 0 else {
                fputs("ERROR: 元件無可見座標且 AXPress 未生效: '\(targetText)'\n", stderr)
                exit(ExitCode.focusFailed.rawValue)
            }
            if let err = prepareFocusSteal(app: app, axApp: axApp, requireFrontmost: true) {
                exit(err.rawValue)
            }
            // Re-read rect after raising window in case Space/window position shifted.
            let freshRect = getRect(el)
            let clickX = freshRect.width > 0 ? Double(freshRect.midX) : item.midX
            let clickY = freshRect.height > 0 ? Double(freshRect.midY) : item.midY

            if let hitPid = hitTestTopWindowPid(x: clickX, y: clickY), hitPid != app.processIdentifier {
                _ = finishFocusSteal()
                fputs("ERROR: 座標 (\(clickX),\(clickY)) 最上層視窗屬於 PID=\(hitPid) 而非目標 PID=\(app.processIdentifier)\n", stderr)
                exit(ExitCode.focusFailed.rawValue)
            }
            clickPoint(x: clickX, y: clickY)
            let restored = finishFocusSteal()
            emitCompactJSON(ClickResultOut(ok: true, method: "cgevent_restore", verified: "hid_sent", focusRestored: restored, clicked: item))
            exit(ExitCode.ok.rawValue)
        }
    }

    if fallbackOCR {
        let win = visibleMainWindows(appName).first
        let tmpDir = "/Volumes/disk1/tmp/visual_verify"
        try? FileManager.default.createDirectory(atPath: tmpDir, withIntermediateDirectories: true)
        let tmpShot = "\(tmpDir)/ocr_click_\(ProcessInfo.processInfo.processIdentifier).png"
        defer { try? FileManager.default.removeItem(atPath: tmpShot) }

        let capRes = captureImage(win: win, boundsMode: false, fullMode: win == nil, outPath: tmpShot)
        if capRes.ok {
            let frame = targetFrame(win: win, fullMode: win == nil)
            let (_, boxes) = recognizeOCRBoxes(imagePath: tmpShot, frame: frame)
            let ocrMatches = boxes.filter { b in
                guard b.y >= Int(minY) else { return false }
                return containsMatch ? b.text.lowercased().contains(targetText.lowercased()) : b.text == targetText
            }
            if let hitBox = selectMatch(ocrMatches, args: args) {
                if focusMode == .never {
                    // Under --focus never, do not steal focus; attempt postToPid only on native non-browser apps.
                    if isBrowserApp(app, appName) {
                        fputs("ERROR: --focus never 下禁止對瀏覽器送出前景 OCR 點擊\n", stderr)
                        exit(ExitCode.focusFailed.rawValue)
                    }
                    let ok = postMouseClickToPid(pid: app.processIdentifier, x: hitBox.midX, y: hitBox.midY)
                    emitCompactJSON(OCRClickResultOut(ok: ok, mode: "ocr_fallback", method: "postToPid_ocr", focusRestored: false, clicked: hitBox))
                    exit(ok ? ExitCode.ok.rawValue : ExitCode.focusFailed.rawValue)
                }

                if let err = prepareFocusSteal(app: app, axApp: axApp, requireFrontmost: true) {
                    exit(err.rawValue)
                }
                if let hitPid = hitTestTopWindowPid(x: hitBox.midX, y: hitBox.midY), hitPid != app.processIdentifier {
                    _ = finishFocusSteal()
                    fputs("ERROR: OCR 命中座標被 PID=\(hitPid) 遮蔽，中止點擊\n", stderr)
                    exit(ExitCode.focusFailed.rawValue)
                }
                clickPoint(x: hitBox.midX, y: hitBox.midY)
                let restored = finishFocusSteal()
                emitCompactJSON(OCRClickResultOut(ok: true, mode: "ocr_fallback", method: "ocr_restore", focusRestored: restored, clicked: hitBox))
                exit(ExitCode.ok.rawValue)
            }
        }
    }

    fputs("ERROR: 找不到符合 '\(targetText)' 的可點擊元素\n", stderr)
    exit(ExitCode.notFound.rawValue)

case "key":
    guard let appName = flagValue(args, "--app"), let kName = flagValue(args, "--key"),
          let app = findApp(appName), let code = keyCode(for: kName) else {
        fputs("ERROR: 需要有效的 --app 與 --key\n", stderr)
        exit(ExitCode.error.rawValue)
    }
    let axApp = AXUIElementCreateApplication(app.processIdentifier)
    let focusMode = resolveFocusMode(args, explicitMode: flagValue(args, "--mode"))
    let flags = modifierFlags(from: args)

    struct KeyResultOut: Codable { let ok: Bool; let key: String; let cmd: Bool; let method: String; let focusRestored: Bool }

    if focusMode != .always {
        let beforeWinCount = (getAttr(axApp, kAXWindowsAttribute) as? [AXUIElement])?.count ?? 0
        let beforeTitle: String = {
            if let w = (getAttr(axApp, kAXWindowsAttribute) as? [AXUIElement])?.first {
                return (getAttr(w, kAXTitleAttribute) as? String) ?? ""
            }
            return ""
        }()
        sendKey(code, flags: flags, toPid: app.processIdentifier)
        Thread.sleep(forTimeInterval: 0.15)
        let terminated = app.isTerminated
        let afterWinCount = terminated ? 0 : ((getAttr(axApp, kAXWindowsAttribute) as? [AXUIElement])?.count ?? 0)
        let afterTitle: String = terminated ? "" : {
            if let w = (getAttr(axApp, kAXWindowsAttribute) as? [AXUIElement])?.first {
                return (getAttr(w, kAXTitleAttribute) as? String) ?? ""
            }
            return ""
        }()
        // For close/quit/escape/native keys, postToPid succeeds directly without focus theft.
        if terminated || afterWinCount != beforeWinCount || afterTitle != beforeTitle || focusMode == .never || !isBrowserApp(app, appName) {
            emitCompactJSON(KeyResultOut(ok: true, key: kName, cmd: args.contains("--cmd"), method: "postToPid", focusRestored: false))
            exit(ExitCode.ok.rawValue)
        }
    }

    if let err = prepareFocusSteal(app: app, axApp: axApp, requireFrontmost: true) {
        exit(err.rawValue)
    }
    sendKey(code, flags: flags, toPid: nil)
    let restored = finishFocusSteal()
    emitCompactJSON(KeyResultOut(ok: true, key: kName, cmd: args.contains("--cmd"), method: "cgevent_restore", focusRestored: restored))

case "paste":
    guard let appName = flagValue(args, "--app"), let app = findApp(appName) else {
        fputs("ERROR: --app 必填或找不到運行中的目標 App\n", stderr)
        exit(ExitCode.error.rawValue)
    }
    let rawText: String
    if let t = flagValue(args, "--text") {
        rawText = t
    } else if args.contains("--stdin") {
        let data = FileHandle.standardInput.readDataToEndOfFile()
        rawText = String(data: data, encoding: .utf8) ?? ""
    } else {
        fputs("ERROR: 需要 --text <str> 或 --stdin\n", stderr)
        exit(ExitCode.error.rawValue)
    }

    let axApp = AXUIElementCreateApplication(app.processIdentifier)
    enableWebAccessibility(axApp)
    let focusMode = resolveFocusMode(args)
    let submitted = args.contains("--submit")
    let restoreClipboardFlag = args.contains("--restore-clipboard")
    let concealed = args.contains("--concealed")

    struct PasteResultOut: Codable { let ok: Bool; let chars: Int; let submitted: Bool; let method: String; let focusRestored: Bool }

    // Stage L0 for native text fields (when --title is given and no --submit, try background AXValue set first).
    if focusMode != .always && !submitted {
        if let inputTitle = flagValue(args, "--title") {
            let roleStr = flagValue(args, "--role") ?? "AXTextArea,AXTextField"
            let roles = Set(roleStr.split(separator: ",").map { String($0).trimmingCharacters(in: .whitespaces) })
            let containsMatch = args.contains("--contains")
            var found: [(AXUIElement, AXItem)] = []
            for root in collectRoots(axApp, scope: "window") {
                walkAX(root, depth: 0, maxDepth: 38, roles: roles, query: nil, minY: 0, requireRect: false, out: &found)
            }
            if let target = selectMatch(found.filter { matchField($0.1, target: inputTitle, contains: containsMatch) }, args: args) {
                let err = AXUIElementSetAttributeValue(target.0, kAXValueAttribute as CFString, rawText as CFTypeRef)
                if err == .success {
                    Thread.sleep(forTimeInterval: 0.1)
                    if let readBack = getAttr(target.0, kAXValueAttribute) as? String, readBack.contains(rawText.prefix(24)) {
                        emitCompactJSON(PasteResultOut(ok: true, chars: rawText.count, submitted: false, method: "axvalue", focusRestored: false))
                        exit(ExitCode.ok.rawValue)
                    }
                }
            }
        }
    }

    if focusMode == .never {
        fputs("ERROR: --focus never 下無法執行前景 Cmd+V 貼上\n", stderr)
        exit(ExitCode.focusFailed.rawValue)
    }

    if let err = prepareFocusSteal(app: app, axApp: axApp, requireFrontmost: true) {
        exit(err.rawValue)
    }

    if let xs = flagValue(args, "--x"), let ys = flagValue(args, "--y"),
       let x = Double(xs), let y = Double(ys) {
        clickPoint(x: x, y: y)
        Thread.sleep(forTimeInterval: 0.2)
    } else if let inputTitle = flagValue(args, "--title") {
        let roleStr = flagValue(args, "--role") ?? "AXTextArea,AXTextField,AXButton"
        let roles = Set(roleStr.split(separator: ",").map { String($0).trimmingCharacters(in: .whitespaces) })
        let topWin = visibleMainWindows(appName).first
        let minY = defaultMinY(explicit: flagValue(args, "--min-y"), app: app, appName: appName, scope: "window", winOriginY: topWin?.y)
        let containsMatch = args.contains("--contains")
        var found: [(AXUIElement, AXItem)] = []
        for root in collectRoots(axApp, scope: "window") {
            walkAX(root, depth: 0, maxDepth: 38, roles: roles, query: nil, minY: minY, requireRect: true, out: &found)
        }
        let matches = found.filter { (_, it) in matchField(it, target: inputTitle, contains: containsMatch) }
        guard let target = selectMatch(matches, args: args) else {
            _ = finishFocusSteal()
            fputs("ERROR: 找不到輸入框 '\(inputTitle)'\n", stderr)
            exit(ExitCode.notFound.rawValue)
        }
        let r = target.1
        let clickX = r.width > 260 ? Double(r.x) + min(180.0, Double(r.width) * 0.3) : r.midX
        clickPoint(x: clickX, y: r.midY)
        Thread.sleep(forTimeInterval: 0.2)
    }

    let pbBackup = restoreClipboardFlag ? backupPasteboard() : []
    let expectedCC = writePasteboardText(rawText, concealed: concealed)
    sendKey(9, flags: .maskCommand) // Cmd+V
    Thread.sleep(forTimeInterval: 0.35)
    if submitted {
        sendKey(36) // Return
        Thread.sleep(forTimeInterval: 0.2)
    }
    if restoreClipboardFlag {
        restorePasteboard(pbBackup, expectedChangeCount: expectedCC)
    }
    let restored = finishFocusSteal()
    emitCompactJSON(PasteResultOut(ok: true, chars: rawText.count, submitted: submitted, method: "paste_restore", focusRestored: restored))

case "menu":
    guard let appName = flagValue(args, "--app"), let pathStr = flagValue(args, "--path"),
          let app = findApp(appName) else {
        fputs("ERROR: 需要 --app 與 --path\n", stderr)
        exit(ExitCode.error.rawValue)
    }
    let delim = flagValue(args, "--delimiter") ?? ">"
    let parts = pathStr.split(separator: Character(delim)).map { String($0).trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
    guard !parts.isEmpty else {
        fputs("ERROR: --path 格式無效\n", stderr)
        exit(ExitCode.error.rawValue)
    }

    let axApp = AXUIElementCreateApplication(app.processIdentifier)
    let focusMode = resolveFocusMode(args, explicitMode: "ax")
    let prevBeforeL0 = (focusMode == .auto && restoreFocusFlag) ? NSWorkspace.shared.frontmostApplication : nil
    let prevWinBeforeL0: AXUIElement? = prevBeforeL0.flatMap {
        let axP = AXUIElementCreateApplication($0.processIdentifier)
        return getAttr(axP, kAXFocusedWindowAttribute) as! AXUIElement?
    }
    var didSteal = false
    if focusMode == .always {
        if let err = prepareFocusSteal(app: app, axApp: axApp, requireFrontmost: false) { exit(err.rawValue) }
        didSteal = true
    }

    func runMenuTraversal(axApp: AXUIElement, parts: [String]) -> (ok: Bool, traversed: [String], errMsg: String?) {
        guard let mbObj = getAttr(axApp, kAXMenuBarAttribute) else {
            return (false, [], "找不到目標 App 的系統選單列 (AXMenuBar)")
        }
        var curContainer = mbObj as! AXUIElement
        var traversed: [String] = []

        for seg in parts {
            let normSeg = normalizeEllipsis(seg)
            let bareSeg = stripEllipsis(seg)
            guard let children = getAttr(curContainer, kAXChildrenAttribute) as? [AXUIElement] else {
                if !traversed.isEmpty { sendKey(53, toPid: app.processIdentifier) }
                return (false, traversed, "選單節點無子項，停在 '\(seg)'")
            }
            var hit: AXUIElement?
            var hitTitle = ""
            for child in children {
                let t = (getAttr(child, kAXTitleAttribute) as? String) ?? ""
                if t == seg || normalizeEllipsis(t) == normSeg || (!bareSeg.isEmpty && stripEllipsis(t) == bareSeg) {
                    hit = child; hitTitle = t; break
                }
            }
            if hit == nil {
                for child in children {
                    let t = (getAttr(child, kAXTitleAttribute) as? String) ?? ""
                    if !t.isEmpty && normalizeEllipsis(t).lowercased().contains(bareSeg.lowercased()) {
                        hit = child; hitTitle = t; break
                    }
                }
            }
            guard let chosen = hit else {
                if !traversed.isEmpty { sendKey(53, toPid: app.processIdentifier) }
                return (false, traversed, "選單找不到 '\(seg)'")
            }
            let err = AXUIElementPerformAction(chosen, kAXPressAction as CFString)
            if err != .success {
                if !traversed.isEmpty { sendKey(53, toPid: app.processIdentifier) }
                return (false, traversed, "選單 AXPress '\(hitTitle)' 失敗 (code=\(err.rawValue))")
            }
            traversed.append(hitTitle)
            Thread.sleep(forTimeInterval: 0.12)
            if let subChildren = getAttr(chosen, kAXChildrenAttribute) as? [AXUIElement], let subMenu = subChildren.first {
                curContainer = subMenu
            }
        }
        return (true, traversed, nil)
    }

    var res = runMenuTraversal(axApp: axApp, parts: parts)
    if !res.ok && focusMode == .auto {
        // Fallback: some apps populate AXMenuBar children only when foregrounded.
        if let err = prepareFocusSteal(app: app, axApp: axApp, requireFrontmost: false) { exit(err.rawValue) }
        didSteal = true
        res = runMenuTraversal(axApp: axApp, parts: parts)
    }

    var restored = didSteal ? finishFocusSteal() : false
    if !didSteal && focusMode == .auto && restoreFocusFlag,
       let prevApp = prevBeforeL0,
       prevApp.processIdentifier != app.processIdentifier,
       !prevApp.isTerminated {
        let watchDeadline = Date().addingTimeInterval(0.75)
        while Date() < watchDeadline {
            RunLoop.main.run(until: Date().addingTimeInterval(0.06))
            if NSWorkspace.shared.frontmostApplication?.processIdentifier == app.processIdentifier {
                prevApp.activate(options: [])
                if let pw = prevWinBeforeL0 {
                    AXUIElementPerformAction(pw, kAXRaiseAction as CFString)
                }
                RunLoop.main.run(until: Date().addingTimeInterval(0.08))
                restored = true
                break
            }
        }
    }
    guard res.ok else {
        fputs("ERROR: \(res.errMsg ?? "menu failed")\n", stderr)
        exit(ExitCode.notFound.rawValue)
    }
    struct MenuOut: Codable { let ok: Bool; let traversed: [String]; let method: String; let focusRestored: Bool }
    emitCompactJSON(MenuOut(ok: true, traversed: res.traversed, method: didSteal ? "axmenu_restore" : (restored ? "axmenu_self_restore" : "axmenu_nofocus"), focusRestored: restored))

case "wait":
    // Polling wait is zero-focus by default unless --activate is explicitly passed.
    let appearTarget = flagValue(args, "--appear")
    let disappearTarget = flagValue(args, "--disappear")
    guard let appName = flagValue(args, "--app"),
          (appearTarget != nil || disappearTarget != nil),
          let app = findApp(appName) else {
        fputs("ERROR: 需要 --app 與 (--appear <text> | --disappear <text>)\n", stderr)
        exit(ExitCode.error.rawValue)
    }
    let axApp = AXUIElementCreateApplication(app.processIdentifier)
    enableWebAccessibility(axApp)
    if explicitActivate && !args.contains("--no-activate") {
        _ = activateTargetWindow(app, axApp, requireFrontmost: false)
    }

    let scope = flagValue(args, "--scope") ?? "window"
    let roleStr = flagValue(args, "--role") ?? "AXButton,AXStaticText,AXLink,AXTextField,AXTextArea"
    let roles = Set(roleStr.split(separator: ",").map { String($0).trimmingCharacters(in: .whitespaces) })
    let autoPressList = (flagValue(args, "--auto-press") ?? "")
        .split(separator: ",")
        .map { String($0).trimmingCharacters(in: .whitespaces) }
        .filter { !$0.isEmpty }
    let timeoutSec = Double(flagValue(args, "--timeout") ?? "45") ?? 45
    let intervalSec = max(0.5, Double(flagValue(args, "--interval") ?? "2") ?? 2)
    let tailCount = Int(flagValue(args, "--tail") ?? "25") ?? 25
    let containsMatch = args.contains("--contains") || (appearTarget != nil || disappearTarget != nil)

    let deadline = Date().addingTimeInterval(timeoutSec)
    var autoPressed: [String] = []
    var met = false
    var lastItems: [AXItem] = []

    while true {
        var found: [(AXUIElement, AXItem)] = []
        for root in collectRoots(axApp, scope: scope) {
            walkAX(root, depth: 0, maxDepth: 38, roles: roles, query: nil, minY: 0, requireRect: false, out: &found)
        }
        if !autoPressList.isEmpty {
            for (el, it) in found where it.role == "AXButton" {
                if autoPressList.contains(where: { it.title == $0 || it.desc == $0 }) {
                    if AXUIElementPerformAction(el, kAXPressAction as CFString) == .success {
                        autoPressed.append(it.title.isEmpty ? it.desc : it.title)
                        Thread.sleep(forTimeInterval: 0.4)
                    }
                }
            }
        }
        lastItems = found.map { $0.1 }
        if let target = appearTarget {
            if lastItems.contains(where: { matchField($0, target: target, contains: containsMatch) }) {
                met = true; break
            }
        } else if let target = disappearTarget {
            if !lastItems.isEmpty && !lastItems.contains(where: { matchField($0, target: target, contains: containsMatch) }) {
                met = true; break
            }
        }
        if Date() >= deadline { break }
        Thread.sleep(forTimeInterval: intervalSec)
    }

    var shotPath = ""
    if let capOut = flagValue(args, "--capture-out") {
        let wins = visibleMainWindows(appName)
        let capRes = captureImage(win: wins.first, boundsMode: false, fullMode: wins.first == nil, outPath: capOut)
        if capRes.ok { shotPath = capOut }
    }

    let tailTexts = lastItems.compactMap { it -> String? in
        let s = !it.value.isEmpty ? it.value : it.title
        return s.isEmpty ? nil : "\(it.role): \(s)"
    }.suffix(tailCount)

    if asJson {
        struct WaitOut: Codable {
            let ok: Bool
            let autoPressed: [String]
            let screenshot: String
            let tail: [String]
        }
        emitJSON(WaitOut(ok: met, autoPressed: autoPressed, screenshot: shotPath, tail: Array(tailTexts)))
    } else {
        print("WAIT ok=\(met) autoPressed=\(autoPressed)")
        for line in tailTexts { print(line) }
    }
    exit(met ? ExitCode.ok.rawValue : ExitCode.captureOrPerm.rawValue)

case "capture":
    guard let appName = flagValue(args, "--app") else {
        fputs("ERROR: 需要 --app <AppName>\n", stderr)
        exit(ExitCode.error.rawValue)
    }
    let fullMode = args.contains("--full")
    let boundsMode = args.contains("--bounds")
    var didSteal = false
    var restored = false
    if boundsMode && explicitActivate && !args.contains("--no-activate"), let app = findApp(appName) {
        let axApp = AXUIElementCreateApplication(app.processIdentifier)
        if let err = prepareFocusSteal(app: app, axApp: axApp, requireFrontmost: false) {
            exit(err.rawValue)
        }
        didSteal = true
    }

    var wins = visibleMainWindows(appName)
    if wins.isEmpty && !boundsMode && !fullMode {
        wins = listVisibleWindows(appFilter: appName, onScreenOnly: false)
            .filter { $0.layer == 0 && $0.width >= 100 && $0.height >= 100 && !$0.title.isEmpty }
    }
    if !fullMode && wins.isEmpty {
        if didSteal { _ = finishFocusSteal() }
        fputs("ERROR: 找不到符合 '\(appName)' 的可見主視窗\n", stderr)
        exit(ExitCode.notFound.rawValue)
    }
    let win = wins.first
    let defaultDir = "/Volumes/disk1/tmp/visual_verify"
    try? FileManager.default.createDirectory(atPath: defaultDir, withIntermediateDirectories: true)
    let safeName = appName.replacingOccurrences(of: " ", with: "_")
    let outPath = flagValue(args, "--out") ?? "\(defaultDir)/\(safeName)_\(Int(Date().timeIntervalSince1970)).png"

    let capRes = captureImage(win: win, boundsMode: boundsMode, fullMode: fullMode, outPath: outPath)
    if didSteal { restored = finishFocusSteal() }
    if !capRes.ok {
        fputs("ERROR: 截圖失敗 (\(capRes.method))\n", stderr)
        exit(ExitCode.captureOrPerm.rawValue)
    }

    let wantBoxes = args.contains("--boxes")
    let wantOCR = args.contains("--ocr") || wantBoxes
    var ocrText = ""
    var boxes: [OCRBox] = []
    let frame = targetFrame(win: win, fullMode: fullMode)

    if wantBoxes {
        (ocrText, boxes) = recognizeOCRBoxes(imagePath: outPath, frame: frame)
    } else if wantOCR {
        ocrText = runOCRTextOnly(imagePath: outPath, frame: frame)
    }

    let wid = win?.windowId ?? 0
    if asJson {
        if wantBoxes {
            struct CapBoxesOut: Codable { let ok: Bool; let windowId: Int; let path: String; let method: String; let ocr: String; let boxes: [OCRBox] }
            emitJSON(CapBoxesOut(ok: true, windowId: wid, path: outPath, method: capRes.method, ocr: ocrText, boxes: boxes))
        } else {
            struct CapOut: Codable { let ok: Bool; let windowId: Int; let path: String; let method: String; let ocr: String }
            emitJSON(CapOut(ok: true, windowId: wid, path: outPath, method: capRes.method, ocr: ocrText))
        }
    } else {
        print("CAPTURED: \(outPath) (windowId=\(wid), method=\(capRes.method), focusRestored=\(restored))")
        if !ocrText.isEmpty {
            print("--- MACOS_OCR ---")
            print(ocrText.trimmingCharacters(in: .whitespacesAndNewlines))
        }
        if wantBoxes && !boxes.isEmpty {
            print("--- OCR_BOXES (\(boxes.count)) ---")
            for b in boxes {
                print("[\(b.x),\(b.y),\(b.width),\(b.height)] mid=(\(Int(b.midX)),\(Int(b.midY))) \(b.text)")
            }
        }
    }

default:
    fputs("ERROR: 未知子命令 '\(cmd)'\n", stderr)
    printUsage()
    exit(ExitCode.error.rawValue)
}
