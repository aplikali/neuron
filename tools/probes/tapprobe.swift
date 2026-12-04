// tapprobe — logs system-level keyboard / mouse / scroll events for N seconds (pass-through, never modifies).
import AppKit
import CoreGraphics

setvbuf(stdout, nil, _IOLBF, 0)
let seconds = Double(CommandLine.arguments.dropFirst().first ?? "15") ?? 15
let t0 = Date()
print("tap: AXIsProcessTrusted=\(AXIsProcessTrusted())")

var mouseMoves = 0
let types: [CGEventType] = [.keyDown, .keyUp, .flagsChanged, .mouseMoved, .leftMouseDown, .rightMouseDown,
                            .otherMouseDown, .scrollWheel, .leftMouseDragged]
var mask: CGEventMask = 0
for t in types { mask |= 1 << CGEventMask(t.rawValue) }
mask |= 1 << 14  // NX_SYSDEFINED (media / special keys)

let callback: CGEventTapCallBack = { _, type, event, _ in
    let t = Date().timeIntervalSince(t0)
    switch type {
    case .keyDown, .keyUp, .flagsChanged:
        let code = event.getIntegerValueField(.keyboardEventKeycode)
        let pid = event.getIntegerValueField(.eventSourceUnixProcessID)
        print(String(format: "%6.2fs tap %@ keycode=%lld srcPID=%lld", t, type == .keyDown ? "keyDown" : type == .keyUp ? "keyUp  " : "flags  ", code, pid))
    case .mouseMoved, .leftMouseDragged:
        mouseMoves += 1
        if mouseMoves % 50 == 1 {
            print(String(format: "%6.2fs tap mouseMoved dx=%lld dy=%lld (total %d)", t,
                         event.getIntegerValueField(.mouseEventDeltaX), event.getIntegerValueField(.mouseEventDeltaY), mouseMoves))
        }
    case .scrollWheel:
        print(String(format: "%6.2fs tap scroll dy=%lld dx=%lld", t,
                     event.getIntegerValueField(.scrollWheelEventDeltaAxis1), event.getIntegerValueField(.scrollWheelEventDeltaAxis2)))
    case .tapDisabledByTimeout, .tapDisabledByUserInput:
        print("tap disabled by system")
    default:
        print(String(format: "%6.2fs tap event type=%u", t, type.rawValue))
    }
    return Unmanaged.passUnretained(event)
}

guard let tap = CGEvent.tapCreate(tap: .cgSessionEventTap, place: .headInsertEventTap, options: .defaultTap,
                                  eventsOfInterest: mask, callback: callback, userInfo: nil) else {
    print("tap: cannot create event tap (permission?)"); exit(1)
}
let source = CFMachPortCreateRunLoopSource(nil, tap, 0)
CFRunLoopAddSource(CFRunLoopGetCurrent(), source, .commonModes)
CGEvent.tapEnable(tap: tap, enable: true)
print("tap: listening \(Int(seconds))s")
CFRunLoopRunInMode(.defaultMode, seconds, false)
print("tap: done, \(mouseMoves) mouse moves")
