// CI-only accessibility client. Never requests or grants accessibility trust.
import ApplicationServices
import Foundation

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data((message + "\n").utf8))
    exit(1)
}

guard ProcessInfo.processInfo.environment["GITHUB_ACTIONS"] == "true",
      ProcessInfo.processInfo.environment["RUNNER_OS"] == "macOS" else {
    fail("Isolated hosted macOS fixture required")
}
guard AXIsProcessTrusted() else {
    fail("BLOCKED: hosted accessibility client is not trusted; manual native acceptance required")
}
if CommandLine.arguments == [CommandLine.arguments[0], "--preflight"] {
    print("Existing accessibility trust confirmed; no permission change")
    exit(0)
}
guard CommandLine.arguments.count == 3,
      let pid = Int32(CommandLine.arguments[1]), pid > 1,
      ["Save", "Cancel"].contains(CommandLine.arguments[2]) else {
    fail("Expected fixture PID and exact native action")
}
let action = CommandLine.arguments[2]
let app = AXUIElementCreateApplication(pid)
let timeoutResult = AXUIElementSetMessagingTimeout(app, 1)
guard timeoutResult == .success else { fail("Cannot bound accessibility requests") }

func value(_ element: AXUIElement, _ key: String) -> CFTypeRef? {
    var result: CFTypeRef?
    guard AXUIElementCopyAttributeValue(element, key as CFString, &result) == .success else {
        return nil
    }
    return result
}
func children(_ element: AXUIElement, _ key: String) -> [AXUIElement] {
    value(element, key) as? [AXUIElement] ?? []
}
func text(_ element: AXUIElement, _ key: String) -> String {
    value(element, key) as? String ?? ""
}
func belongs(_ element: AXUIElement) -> Bool {
    var owner: pid_t = 0
    return AXUIElementGetPid(element, &owner) == .success && owner == pid
}
func appendUnique(_ element: AXUIElement, to list: inout [AXUIElement]) {
    if !list.contains(where: { CFEqual($0, element) }) { list.append(element) }
}
func matchingButtons(_ panel: AXUIElement, _ label: String) -> [AXUIElement] {
    var pending = [panel]
    var seen: [AXUIElement] = []
    var matches: [AXUIElement] = []
    while let element = pending.popLast() {
        if seen.contains(where: { CFEqual($0, element) }) { continue }
        appendUnique(element, to: &seen)
        if seen.count > 256 { fail("Native panel control limit exceeded") }
        guard belongs(element) else { continue }
        if text(element, kAXRoleAttribute) == kAXButtonRole,
           text(element, kAXTitleAttribute) == label,
           (value(element, kAXEnabledAttribute) as? Bool) == true {
            appendUnique(element, to: &matches)
        }
        pending.append(contentsOf: children(element, kAXChildrenAttribute))
    }
    return matches
}

let deadline = Date().addingTimeInterval(30)
while Date() < deadline {
    var panels: [AXUIElement] = []
    for window in children(app, kAXWindowsAttribute) where belongs(window) {
        if text(window, kAXTitleAttribute) == "Save as JSON" {
            appendUnique(window, to: &panels)
        }
        // The installed SDK does not expose kAXSheetsAttribute. Inspect
        // direct AXChildren and accept only the actual sheet role.
        for sheet in children(window, kAXChildrenAttribute) where belongs(sheet) {
            if text(sheet, kAXRoleAttribute) == kAXSheetRole {
                appendUnique(sheet, to: &panels)
            }
        }
    }
    var candidates: [AXUIElement] = []
    for panel in panels {
        let save = matchingButtons(panel, "Save")
        let cancel = matchingButtons(panel, "Cancel")
        if save.count > 1 || cancel.count > 1 { fail("Ambiguous native panel buttons") }
        if save.count == 1 && cancel.count == 1 {
            appendUnique(action == "Save" ? save[0] : cancel[0], to: &candidates)
        }
    }
    if candidates.count > 1 { fail("Ambiguous native save panels") }
    if let button = candidates.first {
        let status = AXUIElementPerformAction(button, kAXPressAction as CFString)
        guard status == .success else { fail("Native AX press failed: \(status.rawValue)") }
        print("Invoked fixture native \(action) button")
        exit(0)
    }
    Thread.sleep(forTimeInterval: 0.25)
}
fail("Native save panel not found; no global keyboard fallback")
