import CoreGraphics
import Foundation

// Prints where the pinned picture is, drags it, turns the wheel over it and
// closes it with the right button.
func pinned() -> CGRect? {
    let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    return all.filter { $0["kCGWindowOwnerName"] as? String == "FastScreen" }
        .compactMap { CGRect(dictionaryRepresentation: $0["kCGWindowBounds"] as! CFDictionary) }
        .first { $0.height > 50 }
}
func say(_ what: String) {
    usleep(700_000)
    print(what, pinned().map { "\(Int($0.minX)),\(Int($0.minY)) \(Int($0.width))x\(Int($0.height))" } ?? "none", terminator: "; ")
}
func send(_ type: CGEventType, _ x: Double, _ y: Double, _ button: CGMouseButton = .left) {
    CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: CGPoint(x: x, y: y), mouseButton: button)?.post(tap: .cghidEventTap)
    usleep(100_000)
}
if CommandLine.arguments.contains("close") {
    send(.mouseMoved, 500, 420)
    send(.rightMouseDown, 500, 420, .right)
    send(.rightMouseUp, 500, 420, .right)
    say("closed:")
} else {
    say("pinned:")
    send(.mouseMoved, 400, 300)
    send(.leftMouseDown, 400, 300)
    for i in 1...5 { send(.leftMouseDragged, 400 + 20 * Double(i), 300 + 24 * Double(i)) }
    send(.leftMouseUp, 500, 420)
    say("moved:")
    for _ in 1...3 {
        CGEvent(scrollWheelEvent2Source: nil, units: .line, wheelCount: 1, wheel1: -1, wheel2: 0, wheel3: 0)?.post(tap: .cghidEventTap)
        usleep(200_000)
    }
    say("smaller:")
}
