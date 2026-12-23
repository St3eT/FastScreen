import CoreGraphics
import Foundation

// Presses ⌘⇧2 the way a keyboard does, together with the keys that go with it.
let source = CGEventSource(stateID: .hidSystemState)
func key(_ code: CGKeyCode, _ down: Bool, _ flags: CGEventFlags) {
    let e = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: down)
    e?.flags = flags
    e?.post(tap: .cghidEventTap)
    usleep(50_000)
}
key(55, true, .maskCommand)
key(56, true, [.maskCommand, .maskShift])
key(19, true, [.maskCommand, .maskShift])
key(19, false, [.maskCommand, .maskShift])
key(56, false, .maskCommand)
key(55, false, [])
