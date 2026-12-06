import AppKit
import ApplicationServices
import CoreGraphics
import CortexBridge
import Foundation

public enum AXAdapterKind: String, Sendable, Codable, Equatable {
    case browser
    case pdfReader
    case ide
    case terminal
    case documents
    case directMessage
    case generic
}

public enum AXAbortReason: String, Sendable, Codable, Equatable {
    case notTrusted
    case deniedApp
    case privateWindow
    case secureTextField
    case blockedSecretFile
    case deniedDomain
    case directMessage
    case timeout
    case noWindow
    case capturePaused
    case notSettled
}

public struct AXExtractionBudget: Sendable, Equatable {
    public var maxDepth: Int
    public var maxNodes: Int
    public var timeout: TimeInterval
    public var maxCharacters: Int

    public init(maxDepth: Int = 6, maxNodes: Int = 220, timeout: TimeInterval = 0.015, maxCharacters: Int = 8_000) {
        self.maxDepth = maxDepth
        self.maxNodes = maxNodes
        self.timeout = timeout
        self.maxCharacters = maxCharacters
    }
}

public struct AXExtractorConfiguration: Sendable, Equatable {
    public var budget: AXExtractionBudget
    public var allowDirectMessages: Bool
    public var deniedDomainPatterns: [String]

    public init(
        budget: AXExtractionBudget = AXExtractionBudget(),
        allowDirectMessages: Bool = false,
        deniedDomainPatterns: [String] = SensitiveDomainGuard.defaultPatterns
    ) {
        self.budget = budget
        self.allowDirectMessages = allowDirectMessages
        self.deniedDomainPatterns = deniedDomainPatterns
    }
}

/// Tier-1 Accessibility extraction. Text is volatile: callers must ingest or
/// discard it immediately and must not write it to disk.
public struct AXExtractionResult: Sendable, Equatable {
    public let adapter: AXAdapterKind
    public let sourceLocator: String?
    public let documentTitle: String?
    public let viewportText: String
    public let selectedText: String?
    public let highlights: [String]
    public let pageNumber: Int?
    public let channelOrPane: String?
    public let isPrivateWindow: Bool
    public let isDirectMessage: Bool
    public let aborted: Bool
    public let abortReason: AXAbortReason?
    public let hitTimeout: Bool
    public let hitNodeBudget: Bool
    public let meaningfulCharacterCount: Int
    public let textHash: UInt64
    public let unchanged: Bool
    public let frictionBonus: Double

    public init(
        adapter: AXAdapterKind,
        sourceLocator: String?,
        documentTitle: String?,
        viewportText: String,
        selectedText: String?,
        highlights: [String],
        pageNumber: Int?,
        channelOrPane: String?,
        isPrivateWindow: Bool,
        isDirectMessage: Bool,
        aborted: Bool,
        abortReason: AXAbortReason?,
        hitTimeout: Bool,
        hitNodeBudget: Bool,
        meaningfulCharacterCount: Int,
        textHash: UInt64,
        unchanged: Bool,
        frictionBonus: Double
    ) {
        self.adapter = adapter
        self.sourceLocator = sourceLocator
        self.documentTitle = documentTitle
        self.viewportText = viewportText
        self.selectedText = selectedText
        self.highlights = highlights
        self.pageNumber = pageNumber
        self.channelOrPane = channelOrPane
        self.isPrivateWindow = isPrivateWindow
        self.isDirectMessage = isDirectMessage
        self.aborted = aborted
        self.abortReason = abortReason
        self.hitTimeout = hitTimeout
        self.hitNodeBudget = hitNodeBudget
        self.meaningfulCharacterCount = meaningfulCharacterCount
        self.textHash = textHash
        self.unchanged = unchanged
        self.frictionBonus = frictionBonus
    }

    /// Vision OCR is allowed only for non-sensitive surfaces whose Accessibility
    /// tree did not already yield a private, secret, or messaging payload.
    public var allowsVisionFallback: Bool {
        if isPrivateWindow || isDirectMessage { return false }
        switch abortReason {
        case .privateWindow, .secureTextField, .blockedSecretFile, .deniedDomain, .directMessage, .deniedApp, .capturePaused, .notSettled:
            return false
        case .notTrusted, .timeout, .noWindow, nil:
            break
        }
        switch adapter {
        case .browser, .pdfReader, .ide, .generic:
            return true
        case .terminal, .documents, .directMessage:
            return false
        }
    }

    public var privacySafeDescription: String {
        "AX(adapter=\(adapter.rawValue), chars=\(meaningfulCharacterCount), aborted=\(abortReason?.rawValue ?? "no"), private=\(isPrivateWindow))"
    }

    public func snapshot(event: ObservedWindowEvent) -> PerceptionWindowSnapshot? {
        guard let window = event.focused else { return nil }
        let title: String
        if isPrivateWindow || window.isPrivateWindow {
            title = ""
        } else if !window.title.isEmpty {
            title = window.title
        } else {
            title = documentTitle ?? ""
        }
        let text = aborted ? "" : viewportText
        return PerceptionWindowSnapshot.assemble(
            event: event,
            window: TrackedWindow(
                windowID: window.windowID,
                pid: window.pid,
                bundleIdentifier: window.bundleIdentifier,
                appName: window.appName,
                title: title,
                displayID: window.displayID,
                bounds: window.bounds,
                role: window.role,
                isPrivateWindow: isPrivateWindow || window.isPrivateWindow
            ),
            captureTier: .axTree,
            sourceLocator: aborted ? nil : sourceLocator,
            selectedText: aborted ? nil : selectedText,
            viewportText: text,
            isPrivateWindow: isPrivateWindow || window.isPrivateWindow
        )
    }
}

/// Tier-1 native Accessibility extractor. Call it when
/// `event.isSettled && !event.capturePaused`. The walk enforces a depth cap,
/// a node cap, and a 15ms wall-clock budget, and sets a matching AX messaging
/// timeout so a hung target cannot stall the daemon.
public struct AXTextExtractor: Sendable {
    public var configuration: AXExtractorConfiguration

    public init(configuration: AXExtractorConfiguration = AXExtractorConfiguration()) {
        self.configuration = configuration
    }

    public func extract(from event: ObservedWindowEvent, previousTextHash: UInt64? = nil) async -> AXExtractionResult {
        guard let focused = event.focused else {
            return AXResults.held(adapter: .generic, reason: .noWindow, privateWindow: false)
        }
        if event.capturePaused {
            return AXResults.held(adapter: AppCatalog.kind(of: focused), reason: .capturePaused, privateWindow: focused.isPrivateWindow)
        }
        if !event.isSettled {
            return AXResults.held(adapter: AppCatalog.kind(of: focused), reason: .notSettled, privateWindow: focused.isPrivateWindow)
        }
        return await extract(from: focused, previousTextHash: previousTextHash)
    }

    public func extract(from window: TrackedWindow, previousTextHash: UInt64? = nil) async -> AXExtractionResult {
        let configuration = self.configuration
        return await MainActor.run {
            AXEngine.extract(window: window, configuration: configuration, previousTextHash: previousTextHash)
        }
    }
}

public enum SecretPathGuard {
    public static func isBlocked(_ path: String) -> Bool {
        let parts = path.split { $0 == "/" || $0 == "\\" }.map { String($0).lowercased() }
        for name in parts where !name.isEmpty {
            if name == ".env" || name.hasPrefix(".env.") { return true }
            if name.hasSuffix(".pem") || name.hasSuffix(".key") { return true }
            if name == "secrets" || name.hasPrefix("secrets.") { return true }
        }
        return false
    }
}

public enum SensitiveDomainGuard {
    public static let defaultPatterns: [String] = [
        "bank",
        "chase.com",
        "wellsfargo.com",
        "bankofamerica.com",
        "citibank.com",
        "capitalone.com",
        "americanexpress.com",
        "paypal.com",
        "venmo.com",
        "mychart",
        "mail.google.com",
        "outlook.live.com",
        "outlook.office.com",
        "accounts.google.com",
        "login.microsoftonline.com",
    ]

    public static func isDenied(_ locator: String, patterns: [String] = defaultPatterns) -> Bool {
        guard let host = host(of: locator) else { return false }
        for pattern in patterns {
            let needle = pattern.lowercased().replacingOccurrences(of: "*", with: "")
            if !needle.isEmpty && host.contains(needle) { return true }
        }
        return false
    }

    public static func sanitize(_ raw: String) -> String? {
        let text = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty, text.count <= 2_048, !text.contains(" "), !text.contains("\n") else { return nil }
        if text.hasPrefix("http://") || text.hasPrefix("https://") || text.hasPrefix("file://") {
            return stripQuery(text)
        }
        let host = text.split(separator: "/").first.map(String.init) ?? text
        let codeExtensions = [".swift", ".rs", ".py", ".ts", ".js", ".go", ".md", ".json", ".pdf", ".txt"]
        if codeExtensions.contains(where: { host.lowercased().hasSuffix($0) }) { return nil }
        guard host.range(of: #"^[A-Za-z0-9.-]+\.[A-Za-z]{2,}$"#, options: .regularExpression) != nil else { return nil }
        return stripQuery("https://" + text)
    }

    private static func host(of locator: String) -> String? {
        URL(string: locator)?.host?.lowercased()
    }

    private static func stripQuery(_ raw: String) -> String {
        guard var components = URLComponents(string: raw) else { return raw }
        components.query = nil
        components.fragment = nil
        return components.string ?? raw
    }
}

public enum SecretScrubber {
    public static func scrub(_ text: String) -> String {
        var value = text
        for expression in expressions {
            let range = NSRange(value.startIndex..<value.endIndex, in: value)
            value = expression.stringByReplacingMatches(in: value, range: range, withTemplate: "[redacted]")
        }
        return value
    }

    public static func looksSecret(_ text: String) -> Bool {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty { return false }
        if scrub(trimmed) != trimmed { return true }
        if trimmed.count >= 12, !trimmed.contains(where: { $0.isWhitespace }), shannonEntropy(trimmed) > 4.2 {
            return true
        }
        return false
    }

    public static func shannonEntropy(_ text: String) -> Double {
        guard !text.isEmpty else { return 0 }
        var counts: [Character: Int] = [:]
        for character in text {
            counts[character, default: 0] += 1
        }
        let total = Double(text.count)
        var entropy = 0.0
        for count in counts.values {
            let p = Double(count) / total
            entropy -= p * (log(p) / log(2))
        }
        return entropy
    }

    private static let expressions: [NSRegularExpression] = {
        let patterns = [
            #"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----"#,
            #"\bAKIA[0-9A-Z]{16}\b"#,
            #"\bgh[pousr]_[A-Za-z0-9]{20,}\b"#,
            #"\bgithub_pat_[A-Za-z0-9_]{20,}\b"#,
            #"\bxox[baprs]-[A-Za-z0-9-]{10,}"#,
            #"\bsk-[A-Za-z0-9]{20,}\b"#,
            #"(?i)\bbearer\s+[A-Za-z0-9\-._~+/]+=*"#,
            #"(?i)\b(api[_-]?key|secret|password|passwd|token|access[_-]?key)\b\s*[:=]\s*\S+"#,
            #"(?i)([?&](?:api[_-]?key|token|password|secret|access[_-]?key)=)[^&\s]+"#,
        ]
        return patterns.compactMap { try? NSRegularExpression(pattern: $0) }
    }()
}

enum MeaningfulText {
    static func count(_ text: String) -> Int {
        text.unicodeScalars.reduce(into: 0) { count, scalar in
            if CharacterSet.alphanumerics.contains(scalar) { count += 1 }
        }
    }
}

enum TextHash {
    static func fnv64(_ text: String) -> UInt64 {
        var hash: UInt64 = 14_695_981_039_346_656_037
        for byte in text.utf8 {
            hash ^= UInt64(byte)
            hash &*= 1_099_511_628_211
        }
        return hash
    }
}

// MARK: - Engine

private enum AppCatalog {
    static func kind(of window: TrackedWindow) -> AXAdapterKind {
        kind(bundleIdentifier: window.bundleIdentifier, appName: window.appName)
    }

    static func kind(bundleIdentifier: String, appName: String) -> AXAdapterKind {
        let bundle = bundleIdentifier.lowercased()
        let name = appName.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if PrivacyDenyList.isDirectMessageApp(bundle) { return .directMessage }
        if PrivateWindowHint.isBrowser(bundleIdentifier: bundle, appName: name) { return .browser }
        if pdfBundles.contains(bundle) || pdfNames.contains(name) { return .pdfReader }
        if ideBundles.contains(bundle) || bundle.contains("cursor") || ideNames.contains(name) { return .ide }
        if terminalBundles.contains(bundle) || terminalNames.contains(name) { return .terminal }
        if bundle == "com.tinyspeck.slackmacgap" || bundle == "notion.id" || bundle == "md.obsidian"
            || bundle == "com.linear" || bundle.hasPrefix("com.linear.")
            || docNames.contains(name) {
            return .documents
        }
        return .generic
    }

    private static let pdfBundles: Set<String> = [
        "com.apple.preview", "net.sourceforge.skim-app.skim", "org.zotero.zotero", "com.readdle.pdfexpert-mac",
    ]
    private static let pdfNames: Set<String> = ["preview", "skim", "zotero", "pdf expert"]
    private static let ideBundles: Set<String> = [
        "com.todesktop.230313mzl4w4u92", "com.microsoft.vscode", "com.microsoft.vscodeinsiders",
        "com.apple.dt.xcode", "dev.zed.zed",
    ]
    private static let ideNames: Set<String> = ["cursor", "visual studio code", "xcode", "zed"]
    private static let terminalBundles: Set<String> = [
        "dev.warp.warp-stable", "dev.warp.warp-preview", "com.googlecode.iterm2",
        "com.apple.terminal", "com.mitchellh.ghostty",
    ]
    private static let terminalNames: Set<String> = ["warp", "iterm2", "iterm", "terminal", "ghostty"]
    private static let docNames: Set<String> = ["slack", "linear", "notion", "obsidian"]
}

private enum AXResults {
    static func held(adapter: AXAdapterKind, reason: AXAbortReason, privateWindow: Bool) -> AXExtractionResult {
        AXExtractionResult(
            adapter: adapter,
            sourceLocator: nil,
            documentTitle: nil,
            viewportText: "",
            selectedText: nil,
            highlights: [],
            pageNumber: nil,
            channelOrPane: nil,
            isPrivateWindow: privateWindow || reason == .privateWindow,
            isDirectMessage: reason == .directMessage,
            aborted: true,
            abortReason: reason,
            hitTimeout: reason == .timeout,
            hitNodeBudget: false,
            meaningfulCharacterCount: 0,
            textHash: 0,
            unchanged: false,
            frictionBonus: 0
        )
    }

    static func finished(
        adapter: AXAdapterKind,
        sourceLocator: String?,
        documentTitle: String?,
        viewportText: String,
        selectedText: String?,
        highlights: [String],
        pageNumber: Int?,
        channelOrPane: String?,
        isPrivateWindow: Bool,
        isDirectMessage: Bool,
        abortReason: AXAbortReason?,
        hitTimeout: Bool,
        hitNodeBudget: Bool,
        previousTextHash: UInt64?
    ) -> AXExtractionResult {
        let viewport = abortReason == nil ? SecretScrubber.scrub(viewportText) : ""
        let selected = abortReason == nil ? cleanSelection(selectedText) : nil
        let cleanHighlights = abortReason == nil
            ? highlights.compactMap { cleanSelection($0) }.uniqued(limit: 8)
            : []
        let locator = abortReason == nil ? sourceLocator : nil
        let hash = TextHash.fnv64(viewport + "\u{1e}" + (selected ?? ""))
        let bonus = selected == nil ? 0 : FrictionBonus.highlight
        return AXExtractionResult(
            adapter: adapter,
            sourceLocator: locator,
            documentTitle: isPrivateWindow ? nil : documentTitle,
            viewportText: viewport,
            selectedText: selected,
            highlights: cleanHighlights,
            pageNumber: pageNumber,
            channelOrPane: channelOrPane,
            isPrivateWindow: isPrivateWindow,
            isDirectMessage: isDirectMessage,
            aborted: abortReason != nil,
            abortReason: abortReason,
            hitTimeout: hitTimeout,
            hitNodeBudget: hitNodeBudget,
            meaningfulCharacterCount: MeaningfulText.count(viewport + (selected ?? "")),
            textHash: hash,
            unchanged: previousTextHash == hash && previousTextHash != nil,
            frictionBonus: bonus
        )
    }

    private static func cleanSelection(_ raw: String?) -> String? {
        guard let raw else { return nil }
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, !SecretScrubber.looksSecret(trimmed) else { return nil }
        let scrubbed = SecretScrubber.scrub(trimmed).trimmingCharacters(in: .whitespacesAndNewlines)
        if scrubbed.isEmpty || scrubbed == "[redacted]" { return nil }
        return scrubbed
    }
}

private extension Array where Element == String {
    func uniqued(limit: Int) -> [String] {
        var seen: Set<String> = []
        var result: [String] = []
        for item in self {
            let key = item.lowercased()
            if seen.insert(key).inserted {
                result.append(item)
                if result.count == limit { break }
            }
        }
        return result
    }
}

private struct Budget {
    var nodes = 0
    var maxNodes: Int
    var maxDepth: Int
    var timedOut = false
    var exhausted = false
    var stop = false
    let timeout: Float
    private let clock = ContinuousClock()
    private let deadline: ContinuousClock.Instant

    init(configuration: AXExtractionBudget) {
        maxNodes = configuration.maxNodes
        maxDepth = configuration.maxDepth
        timeout = Float(configuration.timeout)
        let milliseconds = max(1, Int((configuration.timeout * 1000).rounded()))
        deadline = clock.now.advanced(by: .milliseconds(milliseconds))
    }

    mutating func allow() -> Bool {
        if stop || timedOut || exhausted { return false }
        if clock.now >= deadline {
            timedOut = true
            return false
        }
        if nodes >= maxNodes {
            exhausted = true
            return false
        }
        nodes += 1
        return true
    }
}

private enum AXBridge {
    static func copy(_ element: AXUIElement, _ attribute: String) -> CFTypeRef? {
        var value: CFTypeRef?
        let error = AXUIElementCopyAttributeValue(element, attribute as CFString, &value)
        guard error == .success else { return nil }
        return value
    }

    static func failedTrust(_ element: AXUIElement, _ attribute: String) -> Bool {
        var value: CFTypeRef?
        let error = AXUIElementCopyAttributeValue(element, attribute as CFString, &value)
        return error == .apiDisabled
    }

    static func string(_ element: AXUIElement, _ attribute: String) -> String? {
        guard let value = copy(element, attribute) else { return nil }
        if let text = value as? String { return text }
        if let text = value as? NSAttributedString { return text.string }
        if let url = value as? URL { return url.absoluteString }
        return nil
    }

    static func role(_ element: AXUIElement) -> String {
        string(element, kAXRoleAttribute as String) ?? ""
    }

    static func element(_ value: CFTypeRef) -> AXUIElement? {
        guard CFGetTypeID(value) == AXUIElementGetTypeID() else { return nil }
        return (value as! AXUIElement)
    }

    static func children(_ element: AXUIElement, timeout: Float) -> [AXUIElement] {
        AXUIElementSetMessagingTimeout(element, timeout)
        guard let value = copy(element, kAXChildrenAttribute as String) else { return [] }
        if let elements = value as? [AXUIElement] { return elements }
        guard let array = value as? NSArray else { return [] }
        var result: [AXUIElement] = []
        result.reserveCapacity(array.count)
        for item in array {
            if let child = item as? AXUIElement {
                result.append(child)
            }
        }
        return result
    }

    static func frame(_ element: AXUIElement, timeout: Float) -> CGRect? {
        AXUIElementSetMessagingTimeout(element, timeout)
        guard let positionRef = copy(element, kAXPositionAttribute as String),
              let sizeRef = copy(element, kAXSizeAttribute as String),
              CFGetTypeID(positionRef) == AXValueGetTypeID(),
              CFGetTypeID(sizeRef) == AXValueGetTypeID() else {
            return nil
        }
        var point = CGPoint.zero
        var size = CGSize.zero
        let position = positionRef as! AXValue
        let axSize = sizeRef as! AXValue
        guard AXValueGetValue(position, .cgPoint, &point), AXValueGetValue(axSize, .cgSize, &size) else { return nil }
        return CGRect(origin: point, size: size)
    }

    static func walk(
        _ element: AXUIElement,
        depth: Int,
        budget: inout Budget,
        visit: (AXUIElement, String, Int) -> WalkAction
    ) {
        guard budget.allow() else { return }
        AXUIElementSetMessagingTimeout(element, budget.timeout)
        let role = role(element)
        switch visit(element, role, depth) {
        case .stop:
            budget.stop = true
            return
        case .skipChildren:
            return
        case .descend:
            guard depth < budget.maxDepth else { return }
            for child in children(element, timeout: budget.timeout) {
                if budget.stop || budget.timedOut || budget.exhausted { return }
                walk(child, depth: depth + 1, budget: &budget, visit: visit)
            }
        }
    }
}

private enum WalkAction {
    case descend
    case skipChildren
    case stop
}

private final class AXBag {
    var lines: [String] = []
    var characters = 0
    var selected: String?
    var url: String?
    var page: Int?
    var hover: String?
    var headings: [String] = []
    var highlights: [String] = []
    var secureAbort = false
    var privateAbort = false
    var directMessage = false
    let limit: Int

    init(limit: Int) { self.limit = limit }

    func append(_ raw: String) {
        let text = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard text.count >= 2, characters < limit else { return }
        if chromeWords.contains(text.lowercased()) { return }
        lines.append(text)
        characters += text.count
    }

    var joined: String {
        let text = lines.joined(separator: "\n")
        if text.count <= limit { return text }
        return String(text.prefix(limit))
    }

    private let chromeWords: Set<String> = [
        "file", "edit", "view", "window", "help", "back", "forward", "reload",
        "stop", "share", "history", "bookmarks", "tab", "close", "new tab",
    ]
}

private enum AXEngine {
    static func extract(window: TrackedWindow, configuration: AXExtractorConfiguration, previousTextHash: UInt64?) -> AXExtractionResult {
        let adapter = AppCatalog.kind(of: window)
        if window.isPrivateWindow || PrivateWindowHint.isPrivate(title: window.title, bundleIdentifier: window.bundleIdentifier, appName: window.appName) {
            return AXResults.held(adapter: adapter, reason: .privateWindow, privateWindow: true)
        }
        if PrivacyDenyList.isHardDenied(window.bundleIdentifier) {
            return AXResults.held(adapter: adapter, reason: .deniedApp, privateWindow: false)
        }
        if adapter == .directMessage && !configuration.allowDirectMessages {
            return AXResults.held(adapter: adapter, reason: .directMessage, privateWindow: false)
        }
        if !AXIsProcessTrusted() {
            return AXResults.held(adapter: adapter, reason: .notTrusted, privateWindow: false)
        }

        var budget = Budget(configuration: configuration.budget)
        let app = AXUIElementCreateApplication(window.pid)
        AXUIElementSetMessagingTimeout(app, Float(configuration.budget.timeout))
        guard budget.allow() else {
            return AXResults.held(adapter: adapter, reason: .timeout, privateWindow: false)
        }
        if AXBridge.failedTrust(app, kAXFocusedWindowAttribute as String) {
            return AXResults.held(adapter: adapter, reason: .notTrusted, privateWindow: false)
        }
        guard let axWindow = resolveWindow(app: app, window: window, budget: &budget) else {
            if budget.timedOut {
                return AXResults.held(adapter: adapter, reason: .timeout, privateWindow: false)
            }
            return AXResults.held(adapter: adapter, reason: .noWindow, privateWindow: false)
        }

        if focusedIsSecure(app: app, budget: &budget) {
            return AXResults.held(adapter: adapter, reason: .secureTextField, privateWindow: false)
        }

        let bag = AXBag(limit: configuration.budget.maxCharacters)
        if let focused = focusedElement(app) {
            bag.selected = AXBridge.string(focused, kAXSelectedTextAttribute as String)
            bag.hover = AXBridge.string(focused, kAXHelpAttribute as String)
        }
        if bag.selected == nil {
            bag.selected = AXBridge.string(axWindow, kAXSelectedTextAttribute as String)
        }

        switch adapter {
        case .browser:
            return extractBrowser(window: window, axWindow: axWindow, bag: bag, budget: &budget, configuration: configuration, previousHash: previousTextHash)
        case .pdfReader:
            return extractPDF(window: window, axWindow: axWindow, bag: bag, budget: &budget, previousHash: previousTextHash)
        case .ide:
            return extractIDE(window: window, axWindow: axWindow, bag: bag, budget: &budget, previousHash: previousTextHash)
        case .terminal:
            return extractTerminal(window: window, axWindow: axWindow, bag: bag, budget: &budget, previousHash: previousTextHash)
        case .documents:
            return extractDocuments(window: window, axWindow: axWindow, bag: bag, budget: &budget, allowDM: configuration.allowDirectMessages, previousHash: previousTextHash)
        case .directMessage:
            return AXResults.held(adapter: adapter, reason: .directMessage, privateWindow: false)
        case .generic:
            collectBody(axWindow, bag: bag, budget: &budget, includeTextFields: false, skipToolbar: true)
            return finish(adapter: .generic, window: window, bag: bag, budget: budget, locator: nil, title: nil, page: nil, channel: window.title, previousHash: previousTextHash, directMessage: false)
        }
    }

    private static func extractBrowser(
        window: TrackedWindow,
        axWindow: AXUIElement,
        bag: AXBag,
        budget: inout Budget,
        configuration: AXExtractorConfiguration,
        previousHash: UInt64?
    ) -> AXExtractionResult {
        harvestChrome(axWindow, bag: bag, budget: &budget, acceptURL: true)
        if bag.privateAbort {
            return AXResults.held(adapter: .browser, reason: .privateWindow, privateWindow: true)
        }
        if let url = bag.url, SensitiveDomainGuard.isDenied(url, patterns: configuration.deniedDomainPatterns) {
            return AXResults.held(adapter: .browser, reason: .deniedDomain, privateWindow: false)
        }
        collectBody(axWindow, bag: bag, budget: &budget, includeTextFields: false, skipToolbar: true)
        if bag.secureAbort {
            return AXResults.held(adapter: .browser, reason: .secureTextField, privateWindow: false)
        }
        if bag.privateAbort {
            return AXResults.held(adapter: .browser, reason: .privateWindow, privateWindow: true)
        }
        let title = AXBridge.string(axWindow, kAXTitleAttribute as String) ?? window.title
        return finish(adapter: .browser, window: window, bag: bag, budget: budget, locator: bag.url, title: title, page: nil, channel: nil, previousHash: previousHash, directMessage: false)
    }

    private static func extractPDF(
        window: TrackedWindow,
        axWindow: AXUIElement,
        bag: AXBag,
        budget: inout Budget,
        previousHash: UInt64?
    ) -> AXExtractionResult {
        let document = AXBridge.string(axWindow, kAXDocumentAttribute as String)
        let title = fileTitle(document) ?? AXBridge.string(axWindow, kAXTitleAttribute as String) ?? window.title
        if SecretPathGuard.isBlocked(document ?? title) {
            return AXResults.held(adapter: .pdfReader, reason: .blockedSecretFile, privateWindow: false)
        }
        harvestChrome(axWindow, bag: bag, budget: &budget, acceptURL: false)
        collectBody(axWindow, bag: bag, budget: &budget, includeTextFields: true, skipToolbar: false)
        let page = bag.page ?? pageNumber(in: window.title) ?? pageNumber(in: bag.joined)
        if let selected = bag.selected { bag.highlights.append(selected) }
        return finish(
            adapter: .pdfReader,
            window: window,
            bag: bag,
            budget: budget,
            locator: document.flatMap(SensitiveDomainGuard.sanitize) ?? title,
            title: title,
            page: page,
            channel: nil,
            previousHash: previousHash,
            directMessage: false
        )
    }

    private static func extractIDE(
        window: TrackedWindow,
        axWindow: AXUIElement,
        bag: AXBag,
        budget: inout Budget,
        previousHash: UInt64?
    ) -> AXExtractionResult {
        let location = EditorLocation.parse(title: window.title, appName: window.appName)
        if location.blocked {
            return AXResults.held(adapter: .ide, reason: .blockedSecretFile, privateWindow: false)
        }
        collectBody(axWindow, bag: bag, budget: &budget, includeTextFields: false, skipToolbar: true)
        let visible = bag.joined
        let extensionName = location.fileName.map { ($0 as NSString).pathExtension.lowercased() } ?? ""
        let viewport: String
        if codeExtensions.contains(extensionName) {
            let comments = commentLines(visible)
            viewport = [comments, bag.hover].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: "\n")
        } else {
            viewport = [visible, bag.hover].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: "\n")
        }
        bag.lines = viewport.isEmpty ? [] : [viewport]
        let locator = location.sourceLocator ?? location.fileName
        let title = [location.workspace, location.fileName].compactMap { $0 }.joined(separator: " / ")
        return finish(adapter: .ide, window: window, bag: bag, budget: budget, locator: locator, title: title.isEmpty ? window.title : title, page: nil, channel: location.workspace, previousHash: previousHash, directMessage: false)
    }

    private static func extractTerminal(
        window: TrackedWindow,
        axWindow: AXUIElement,
        bag: AXBag,
        budget: inout Budget,
        previousHash: UInt64?
    ) -> AXExtractionResult {
        collectBody(axWindow, bag: bag, budget: &budget, includeTextFields: true, skipToolbar: true)
        let filtered = TerminalSignalFilter.extract(bag.joined)
        bag.lines = filtered.isEmpty ? [] : [filtered]
        let pane = AXBridge.string(axWindow, kAXTitleAttribute as String) ?? window.title
        return finish(adapter: .terminal, window: window, bag: bag, budget: budget, locator: nil, title: pane, page: nil, channel: pane, previousHash: previousHash, directMessage: false)
    }

    private static func extractDocuments(
        window: TrackedWindow,
        axWindow: AXUIElement,
        bag: AXBag,
        budget: inout Budget,
        allowDM: Bool,
        previousHash: UInt64?
    ) -> AXExtractionResult {
        collectBody(axWindow, bag: bag, budget: &budget, includeTextFields: false, skipToolbar: true)
        let title = AXBridge.string(axWindow, kAXTitleAttribute as String) ?? window.title
        if !allowDM && (bag.directMessage || DirectMessageHint.matches(title: title, headings: bag.headings)) {
            return AXResults.held(adapter: .documents, reason: .directMessage, privateWindow: false)
        }
        return finish(adapter: .documents, window: window, bag: bag, budget: budget, locator: nil, title: title, page: nil, channel: title, previousHash: previousHash, directMessage: false)
    }

    private static func finish(
        adapter: AXAdapterKind,
        window: TrackedWindow,
        bag: AXBag,
        budget: Budget,
        locator: String?,
        title: String?,
        page: Int?,
        channel: String?,
        previousHash: UInt64?,
        directMessage: Bool
    ) -> AXExtractionResult {
        var reason: AXAbortReason?
        if bag.secureAbort { reason = .secureTextField }
        else if bag.privateAbort { reason = .privateWindow }
        else if budget.timedOut && bag.lines.isEmpty && bag.selected == nil { reason = .timeout }
        return AXResults.finished(
            adapter: adapter,
            sourceLocator: locator,
            documentTitle: title,
            viewportText: bag.joined,
            selectedText: bag.selected,
            highlights: bag.highlights,
            pageNumber: page,
            channelOrPane: channel ?? (window.title.isEmpty ? nil : window.title),
            isPrivateWindow: bag.privateAbort || window.isPrivateWindow,
            isDirectMessage: directMessage,
            abortReason: reason,
            hitTimeout: budget.timedOut,
            hitNodeBudget: budget.exhausted,
            previousTextHash: previousHash
        )
    }

    private static func resolveWindow(app: AXUIElement, window: TrackedWindow, budget: inout Budget) -> AXUIElement? {
        guard budget.allow() else { return nil }
        let focused = focusedWindow(app)
        var candidates: [AXUIElement] = []
        if let value = AXBridge.copy(app, kAXWindowsAttribute as String) as? [AXUIElement] {
            candidates = Array(value.prefix(12))
        } else if let array = AXBridge.copy(app, kAXWindowsAttribute as String) as? NSArray {
            for item in array.prefix(12) {
                if let element = item as? AXUIElement { candidates.append(element) }
            }
        }
        if candidates.isEmpty, let focused { return focused }

        let primary = NSScreen.screens.first { $0.frame.contains(CGPoint(x: 1, y: 1)) }?.frame.height ?? 0
        let target = window.bounds.cocoaRect(primaryHeight: Double(primary)).cgRect
        var best: AXUIElement?
        var bestDistance = CGFloat.greatestFiniteMagnitude
        for candidate in candidates {
            guard budget.allow() else { break }
            AXUIElementSetMessagingTimeout(candidate, budget.timeout)
            let title = AXBridge.string(candidate, kAXTitleAttribute as String) ?? ""
            if !window.title.isEmpty, title == window.title { return candidate }
            if let frame = AXBridge.frame(candidate, timeout: budget.timeout) {
                let dx = frame.midX - target.midX
                let dy = frame.midY - target.midY
                let distance = (dx * dx + dy * dy).squareRoot()
                if distance < bestDistance {
                    bestDistance = distance
                    best = candidate
                }
            }
        }
        return best ?? focused ?? candidates.first
    }

    private static func focusedWindow(_ app: AXUIElement) -> AXUIElement? {
        guard let value = AXBridge.copy(app, kAXFocusedWindowAttribute as String) else { return nil }
        return AXBridge.element(value)
    }

    private static func focusedElement(_ app: AXUIElement) -> AXUIElement? {
        guard let value = AXBridge.copy(app, kAXFocusedUIElementAttribute as String) else { return nil }
        return AXBridge.element(value)
    }

    private static func focusedIsSecure(app: AXUIElement, budget: inout Budget) -> Bool {
        guard budget.allow(), let focused = focusedElement(app) else { return false }
        return AXBridge.role(focused) == (kAXSecureTextFieldRole as String)
    }

    private static func harvestChrome(_ root: AXUIElement, bag: AXBag, budget: inout Budget, acceptURL: Bool) {
        AXBridge.walk(root, depth: 0, budget: &budget) { element, role, depth in
            if role == (kAXSecureTextFieldRole as String) {
                bag.secureAbort = true
                return .stop
            }
            if role == "AXWebArea" { return .skipChildren }
            if depth > 3 { return .skipChildren }
            if let title = AXBridge.string(element, kAXTitleAttribute as String), title.count < 80, PrivateWindowHint.matchesMarker(title) {
                bag.privateAbort = true
                return .stop
            }
            if role == "AXStaticText" || role == "AXHeading" {
                if let text = AXBridge.string(element, kAXValueAttribute as String), text.count < 48, PrivateWindowHint.matchesMarker(text) {
                    bag.privateAbort = true
                    return .stop
                }
            }
            if role == (kAXTextFieldRole as String) || role == "AXComboBox" {
                if let value = AXBridge.string(element, kAXValueAttribute as String) {
                    if acceptURL, let url = SensitiveDomainGuard.sanitize(value) {
                        bag.url = url
                    } else if let page = barePageNumber(value) {
                        bag.page = page
                    }
                }
            }
            if role == "AXStaticText" {
                if let value = AXBridge.string(element, kAXValueAttribute as String), let page = strictPageNumber(value) {
                    bag.page = page
                }
            }
            return .descend
        }
    }

    private static func collectBody(_ root: AXUIElement, bag: AXBag, budget: inout Budget, includeTextFields: Bool, skipToolbar: Bool) {
        let skip: Set<String> = [
            "AXMenuBar", "AXMenu", "AXMenuItem", "AXMenuBarItem", "AXScrollBar",
            "AXSplitter", "AXGrowArea", "AXImage", "AXSlider", "AXProgressIndicator",
        ]
        AXBridge.walk(root, depth: 0, budget: &budget) { element, role, _ in
            if bag.characters >= bag.limit { return .stop }
            if role == (kAXSecureTextFieldRole as String) {
                if AXBridge.string(element, kAXFocusedAttribute as String) == "1" || focusedFlag(element) {
                    bag.secureAbort = true
                    return .stop
                }
                return .skipChildren
            }
            if skip.contains(role) || (skipToolbar && role == "AXToolbar") { return .skipChildren }
            if role == "AXHeading" {
                if let text = AXBridge.string(element, kAXValueAttribute as String) ?? AXBridge.string(element, kAXTitleAttribute as String) {
                    bag.headings.append(text)
                    if DirectMessageHint.matches(title: text, headings: []) { bag.directMessage = true }
                    bag.append(text)
                }
            }
            if role == "AXStaticText" || role == "AXTextArea" || (includeTextFields && role == (kAXTextFieldRole as String)) {
                if let value = AXBridge.string(element, kAXValueAttribute as String) {
                    bag.append(String(value.prefix(12_000)))
                    if let page = strictPageNumber(value) { bag.page = page }
                }
                if let selected = AXBridge.string(element, kAXSelectedTextAttribute as String), !selected.isEmpty {
                    bag.selected = bag.selected ?? selected
                    bag.highlights.append(selected)
                }
            }
            let description = AXBridge.string(element, kAXRoleDescriptionAttribute as String)?.lowercased() ?? ""
            if description.contains("highlight") || description.contains("annotation") {
                if let value = AXBridge.string(element, kAXValueAttribute as String) {
                    bag.highlights.append(value)
                }
            }
            return .descend
        }
    }

    private static func focusedFlag(_ element: AXUIElement) -> Bool {
        guard let value = AXBridge.copy(element, kAXFocusedAttribute as String) else { return false }
        if let number = value as? NSNumber { return number.boolValue }
        if let flag = value as? Bool { return flag }
        return false
    }

    private static func fileTitle(_ document: String?) -> String? {
        guard let document, !document.isEmpty else { return nil }
        if let url = URL(string: document) { return url.lastPathComponent }
        return (document as NSString).lastPathComponent
    }

    private static func pageNumber(in text: String) -> Int? {
        let patterns = [#"page\s+(\d+)"#, #"(\d+)\s+of\s+\d+"#]
        for pattern in patterns {
            guard let expression = try? NSRegularExpression(pattern: pattern, options: .caseInsensitive) else { continue }
            let range = NSRange(text.startIndex..<text.endIndex, in: text)
            guard let match = expression.firstMatch(in: text, range: range), match.numberOfRanges > 1,
                  let slice = Range(match.range(at: 1), in: text),
                  let number = Int(text[slice]), (1...20_000).contains(number) else { continue }
            return number
        }
        return nil
    }

    private static func strictPageNumber(_ text: String) -> Int? {
        pageNumber(in: text.trimmingCharacters(in: .whitespacesAndNewlines))
    }

    private static func barePageNumber(_ text: String) -> Int? {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let number = Int(trimmed), trimmed.count <= 4, (1...20_000).contains(number) else { return nil }
        return number
    }

    private static let codeExtensions: Set<String> = [
        "swift", "rs", "py", "ts", "tsx", "js", "jsx", "go", "c", "cc", "cpp", "h", "hpp",
        "java", "kt", "rb", "m", "mm", "cs", "php", "scala", "lua", "sh", "zsh",
    ]

    private static func commentLines(_ text: String) -> String {
        text.split(separator: "\n", omittingEmptySubsequences: false).filter { line in
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            return trimmed.hasPrefix("//") || trimmed.hasPrefix("///") || trimmed.hasPrefix("/*")
                || trimmed.hasPrefix("*") || trimmed.hasPrefix("#") || trimmed.hasPrefix("--")
                || trimmed.hasPrefix("\"\"\"") || trimmed.hasPrefix("'''")
        }.joined(separator: "\n")
    }
}

private struct EditorLocation {
    var fileName: String?
    var workspace: String?
    var sourceLocator: String?
    var blocked: Bool

    static func parse(title: String, appName: String) -> EditorLocation {
        var stripped = title
        for suffix in [" — \(appName)", " – \(appName)", " - \(appName)", " — \(appName) ", " (\(appName))"] {
            if stripped.hasSuffix(suffix) { stripped.removeLast(suffix.count) }
        }
        let parts = stripped.components(separatedBy: CharacterSet(charactersIn: "—–")).flatMap { piece in
            piece.components(separatedBy: " - ")
        }.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }.filter { !$0.isEmpty }

        var fileName: String?
        var workspace: String?
        var locator: String?
        for part in parts {
            if part.contains("/") || part.contains("\\") {
                locator = part
                fileName = (part as NSString).lastPathComponent
            } else if fileName == nil, part.contains("."), !part.contains(" ") {
                fileName = part
            } else if workspace == nil, part.lowercased() != appName.lowercased() {
                workspace = part
            }
        }
        let candidates = [fileName, locator].compactMap { $0 }
        return EditorLocation(
            fileName: fileName,
            workspace: workspace,
            sourceLocator: locator ?? fileName,
            blocked: candidates.contains(where: SecretPathGuard.isBlocked)
        )
    }
}

private enum DirectMessageHint {
    static func matches(title: String, headings: [String]) -> Bool {
        let samples = [title] + headings
        for sample in samples {
            let value = sample.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            if value.isEmpty { continue }
            if value.contains("direct message") || value == "dm" || value.hasPrefix("@") { return true }
        }
        return false
    }
}

private enum TerminalSignalFilter {
    static func extract(_ text: String) -> String {
        let lines = text.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
        var kept: [String] = []
        var keepNextManLine = false
        for line in lines {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.isEmpty { continue }
            let manHeader = manHeaders.contains(trimmed)
            let keep = manHeader || keepNextManLine || isError(trimmed) || isProfiler(trimmed) || isPrompt(trimmed)
            if keep {
                kept.append(String(trimmed.prefix(400)))
            }
            keepNextManLine = manHeader
            if kept.count == 80 { break }
        }
        return kept.joined(separator: "\n")
    }

    private static let manHeaders: Set<String> = ["NAME", "SYNOPSIS", "DESCRIPTION", "OPTIONS", "EXAMPLES", "SEE ALSO"]

    private static func isError(_ line: String) -> Bool {
        let value = line.lowercased()
        let needles = ["error", "exception", "panic", "fatal", "traceback", "failed", "failure", "segfault", "errno", "warning", "npm err", "undefined reference"]
        return needles.contains { value.contains($0) }
    }

    private static func isProfiler(_ line: String) -> Bool {
        let value = line.lowercased()
        if value.contains("alloc") || value.contains("benchmark") || value.contains("flamegraph") || value.contains("ops/sec") || value.contains("throughput") {
            return true
        }
        return line.range(of: #"\d+(?:\.\d+)?\s?(?:ns|µs|us|ms|sec|seconds)\b"#, options: .regularExpression) != nil
    }

    private static func isPrompt(_ line: String) -> Bool {
        line.contains("$ ") || line.contains("% ") || line.contains("❯ ") || line.lowercased().hasPrefix("usage:")
    }
}
