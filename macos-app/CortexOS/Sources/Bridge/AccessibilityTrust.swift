import Foundation
#if os(macOS)
import AppKit
import ApplicationServices
#endif

public enum AccessibilityTrust {
    public static func isProcessTrusted(prompt: Bool = false) -> Bool {
        #if os(macOS)
        let key = kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String
        let options = [key: prompt] as CFDictionary
        return AXIsProcessTrustedWithOptions(options)
        #else
        return false
        #endif
    }

    @MainActor
    public static func revealSystemSettings() {
        #if os(macOS)
        let candidates = [
            "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Accessibility",
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
        ]
        for candidate in candidates {
            guard let url = URL(string: candidate) else { continue }
            if NSWorkspace.shared.open(url) {
                return
            }
        }
        #endif
    }
}
