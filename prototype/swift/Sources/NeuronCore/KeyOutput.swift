import CoreGraphics
import Foundation

/// Where synthesized key presses go. Implementations: console (dry run), CGEvent,
/// and later Karabiner's virtual HID keyboard or a USB gamepad bridge.
public protocol KeyOutput: AnyObject {
    func keyDown(_ key: Key)
    func keyUp(_ key: Key)
}

/// Dry run: prints key transitions, injects nothing. Needs no permission.
public final class ConsoleKeyOutput: KeyOutput {
    public init() {}
    public func keyDown(_ key: Key) { print("    ⬇︎ \(key)") }
    public func keyUp(_ key: Key) { print("    ⬆︎ \(key)") }
}

public enum KeyOutputError: Error, CustomStringConvertible {
    case postEventAccessDenied

    public var description: String {
        switch self {
        case .postEventAccessDenied:
            "macOS refuse l'injection de touches pour ce processus : autorise-le dans "
                + "Réglages Système → Confidentialité et sécurité → Accessibilité, puis relance-le."
        }
    }
}

/// Injects real key events at the HID level of the window server (seen by every app as typing).
/// Requires the Accessibility / post-event permission for the running process.
public final class CGEventKeyOutput: KeyOutput {
    private let source: CGEventSource?

    public init() throws {
        guard CGPreflightPostEventAccess() else {
            _ = CGRequestPostEventAccess()  // shows the system prompt / adds the app to the list
            throw KeyOutputError.postEventAccessDenied
        }
        source = CGEventSource(stateID: .hidSystemState)
    }

    public func keyDown(_ key: Key) { post(key, down: true) }
    public func keyUp(_ key: Key) { post(key, down: false) }

    private func post(_ key: Key, down: Bool) {
        CGEvent(keyboardEventSource: source, virtualKey: key.code, keyDown: down)?.post(tap: .cghidEventTap)
    }
}
