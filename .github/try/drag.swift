import CoreGraphics
import Foundation

func send(_ type: CGEventType, _ x: Double, _ y: Double) {
    CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: CGPoint(x: x, y: y), mouseButton: .left)?.post(tap: .cghidEventTap)
    usleep(100_000)
}
send(.mouseMoved, 200, 150)
send(.leftMouseDown, 200, 150)
send(.leftMouseDragged, 400, 300)
send(.leftMouseDragged, 800, 450)
send(.leftMouseUp, 800, 450)
