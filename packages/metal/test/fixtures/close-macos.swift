import ApplicationServices
import Foundation

func read(_ element: AXUIElement, _ key: String) -> CFTypeRef? {
    var result: CFTypeRef?
    guard AXUIElementCopyAttributeValue(element, key as CFString, &result) == .success else { return nil }
    return result
}

guard let pid = Int32(CommandLine.arguments[1]), AXIsProcessTrusted() else { exit(2) }
let application = AXUIElementCreateApplication(pid)
for _ in 0..<100 {
    if let window = (read(application, "AXWindows") as? [AXUIElement])?.first,
       let close = read(window, "AXCloseButton") {
        exit(AXUIElementPerformAction(close as! AXUIElement, "AXPress" as CFString) == .success ? 0 : 1)
    }
    Thread.sleep(forTimeInterval: 0.05)
}
exit(1)
