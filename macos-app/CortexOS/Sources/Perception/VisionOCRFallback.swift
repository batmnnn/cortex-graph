import AppKit
import CoreGraphics
import CortexBridge
import Foundation
import ScreenCaptureKit
import Vision

public enum OCRTriggerDenial: String, Sendable, Equatable {
    case optInDisabled
    case appBlocked
    case privacySensitiveSurface
    case axTextSufficient
    case visuallyUnstable
    case perceptualDeltaBelowThreshold
    case thermalOrPowerThrottled
}

public enum VisionOCRFailure: String, Sendable, Equatable {
    case screenRecordingDenied
    case windowNotFound
    case captureFailed
    case recognitionFailed
}

/// Pure trigger checks from PRD §4.1. OCR runs only when every check passes:
/// opt-in, app not blocked, Tier-1 text under 40 characters, visual stability
/// greater than 2.5s, and perceptual dHash delta greater than 8%.
public enum OCRTriggerPolicy {
    public static let minimumMeaningfulCharacters = 40
    public static let minimumStabilitySeconds: TimeInterval = 2.5
    public static let minimumPerceptualDelta = 0.08

    public static func preflight(
        optInEnabled: Bool,
        bundleIdentifier: String,
        isPrivateWindow: Bool,
        axAllowsVisionFallback: Bool,
        axMeaningfulCharacters: Int,
        deniedBundleIdentifiers: Set<String>,
        pressureAllowsOCR: Bool,
        minimumAXCharacters: Int = minimumMeaningfulCharacters
    ) -> OCRTriggerDenial? {
        if !optInEnabled { return .optInDisabled }
        if !pressureAllowsOCR { return .thermalOrPowerThrottled }
        let bundle = bundleIdentifier.lowercased()
        if deniedBundleIdentifiers.contains(bundle) || PrivacyDenyList.isHardDenied(bundle) || PrivacyDenyList.isDirectMessageApp(bundle) {
            return .appBlocked
        }
        if isPrivateWindow || !axAllowsVisionFallback { return .privacySensitiveSurface }
        if axMeaningfulCharacters >= minimumAXCharacters { return .axTextSufficient }
        return nil
    }

    public static func frameAllows(
        stableFor: TimeInterval,
        perceptualDelta: Double,
        minimumStability: TimeInterval = minimumStabilitySeconds,
        minimumDelta: Double = minimumPerceptualDelta
    ) -> OCRTriggerDenial? {
        if stableFor <= minimumStability { return .visuallyUnstable }
        if perceptualDelta <= minimumDelta { return .perceptualDeltaBelowThreshold }
        return nil
    }
}

public struct VisionOCRResult: Sendable, Equatable {
    public let windowID: UInt32
    public let text: String
    public let meaningfulCharacterCount: Int
    public let textHash: UInt64
    public let perceptualHash: UInt64
    public let perceptualDelta: Double
    public let croppedToChangedTiles: Bool
    public let observedAt: Date

    public func snapshot(event: ObservedWindowEvent, sourceLocator: String?) -> PerceptionWindowSnapshot? {
        guard let window = event.focused else { return nil }
        return PerceptionWindowSnapshot.assemble(
            event: event,
            window: window,
            captureTier: .visionOcr,
            sourceLocator: sourceLocator,
            selectedText: nil,
            viewportText: text,
            isPrivateWindow: window.isPrivateWindow
        )
    }
}

public enum VisionOCRAttempt: Sendable, Equatable {
    case skipped(OCRTriggerDenial)
    case recognized(VisionOCRResult)
    case failed(VisionOCRFailure)
}

/// Opt-in Tier-2 fallback. One `SCScreenshotManager` frame, Vision `.accurate`
/// with language correction on the Apple Neural Engine, then the pixel buffer
/// is overwritten and released. Nothing is written to disk.
@available(macOS 14.0, *)
public final class VisionOCRFallback: @unchecked Sendable {
    public struct Configuration: Sendable, Equatable {
        public var isOptInEnabled: Bool
        public var deniedBundleIdentifiers: Set<String>
        public var minimumAXCharacters: Int
        public var minimumStability: TimeInterval
        public var minimumDHashDelta: Double

        public init(
            isOptInEnabled: Bool = false,
            deniedBundleIdentifiers: Set<String> = PrivacyDenyList.ocrDeniedBundleIDs,
            minimumAXCharacters: Int = OCRTriggerPolicy.minimumMeaningfulCharacters,
            minimumStability: TimeInterval = OCRTriggerPolicy.minimumStabilitySeconds,
            minimumDHashDelta: Double = OCRTriggerPolicy.minimumPerceptualDelta
        ) {
            self.isOptInEnabled = isOptInEnabled
            self.deniedBundleIdentifiers = Set(deniedBundleIdentifiers.map { $0.lowercased() })
            self.minimumAXCharacters = minimumAXCharacters
            self.minimumStability = minimumStability
            self.minimumDHashDelta = minimumDHashDelta
        }
    }

    private let lock = NSLock()
    private var configuration: Configuration
    private var memory: [UInt32: FrameMemory] = [:]
    private var inFlight: Set<UInt32> = []
    /// Consecutive samples closer than this are treated as still in motion.
    private let contentMotionEpsilon = 0.02

    public init(configuration: Configuration = Configuration()) {
        self.configuration = configuration
    }

    public func updateConfiguration(_ configuration: Configuration) {
        lock.lock()
        self.configuration = configuration
        lock.unlock()
    }

    /// `pressureAllowsOCR` should be `ThermalBatteryGuard`'s `allowsVisionOCR`.
    /// Call on the settled-focus cadence. The first stable sample only arms a
    /// baseline; OCR runs on a later sample that stayed still for > 2.5s and
    /// differs from the previous OCR by > 8%.
    public func attempt(
        window: TrackedWindow,
        axMeaningfulCharacters: Int,
        axAllowsVisionFallback: Bool,
        pressureAllowsOCR: Bool
    ) async -> VisionOCRAttempt {
        let configuration = currentConfiguration()
        if let denial = OCRTriggerPolicy.preflight(
            optInEnabled: configuration.isOptInEnabled,
            bundleIdentifier: window.bundleIdentifier,
            isPrivateWindow: window.isPrivateWindow,
            axAllowsVisionFallback: axAllowsVisionFallback,
            axMeaningfulCharacters: axMeaningfulCharacters,
            deniedBundleIdentifiers: configuration.deniedBundleIdentifiers,
            pressureAllowsOCR: pressureAllowsOCR,
            minimumAXCharacters: configuration.minimumAXCharacters
        ) {
            return .skipped(denial)
        }

        let now = Date()
        guard beginAttempt(window.windowID) else { return .skipped(.visuallyUnstable) }
        defer { endAttempt(window.windowID) }
        if let denial = geometryGate(window: window, now: now, minimumStability: configuration.minimumStability) {
            return .skipped(denial)
        }

        let frame: VolatileFrame?
        do {
            let captured = try await capture(window)
            frame = VolatileFrame(source: captured, maxSide: 1600)
        } catch {
            noteSampleTime(windowID: window.windowID, now: now)
            return .failed(Self.failure(from: error))
        }
        guard let frame, let hash = FrameFingerprint.dHash(frame.image), let tiles = FrameFingerprint.tiles(frame.image) else {
            frame?.releasePixels()
            return .failed(.captureFailed)
        }
        defer { frame.releasePixels() }

        let decision = consumeSample(
            window: window,
            hash: hash,
            tiles: tiles,
            now: now,
            minimumStability: configuration.minimumStability,
            minimumDelta: configuration.minimumDHashDelta
        )
        switch decision {
        case .wait(let denial):
            return .skipped(denial)
        case .recognize(let delta, let previousTiles):
            let crop = FrameFingerprint.crop(frame.image, previous: previousTiles, current: tiles)
            let recognized = autoreleasepool { () -> String? in
                let image = crop.image ?? frame.image
                guard let image else { return nil }
                return recognize(image)
            }
            guard let recognized else { return .failed(.recognitionFailed) }
            let text = SecretScrubber.scrub(recognized)
            rememberOCR(windowID: window.windowID, hash: hash, tiles: tiles, now: now)
            return .recognized(VisionOCRResult(
                windowID: window.windowID,
                text: text,
                meaningfulCharacterCount: MeaningfulText.count(text),
                textHash: TextHash.fnv64(text),
                perceptualHash: hash,
                perceptualDelta: delta,
                croppedToChangedTiles: crop.cropped,
                observedAt: now
            ))
        }
    }

    // MARK: - Stability

    private enum SampleDecision {
        case wait(OCRTriggerDenial)
        case recognize(delta: Double, previousTiles: [UInt8]?)
    }

    private func geometryGate(window: TrackedWindow, now: Date, minimumStability: TimeInterval) -> OCRTriggerDenial? {
        lock.lock()
        defer { lock.unlock() }
        memory = memory.filter { now.timeIntervalSince($0.value.touched) < 600 }
        guard var existing = memory[window.windowID] else { return nil }
        existing.touched = now
        if existing.bounds != window.bounds {
            existing.bounds = window.bounds
            existing.lastMotionAt = now
            existing.lastSampleAt = now
            existing.lastSampleHash = nil
            memory[window.windowID] = existing
            return .visuallyUnstable
        }
        if let last = existing.lastSampleAt, now.timeIntervalSince(last) < minimumStability {
            memory[window.windowID] = existing
            return .visuallyUnstable
        }
        memory[window.windowID] = existing
        return nil
    }

    private func consumeSample(
        window: TrackedWindow,
        hash: UInt64,
        tiles: [UInt8],
        now: Date,
        minimumStability: TimeInterval,
        minimumDelta: Double
    ) -> SampleDecision {
        lock.lock()
        defer { lock.unlock() }
        var existing = memory[window.windowID] ?? FrameMemory(
            bounds: window.bounds,
            lastSampleAt: nil,
            lastSampleHash: nil,
            lastMotionAt: now,
            lastOCRHash: nil,
            ocrTiles: nil,
            touched: now
        )
        existing.touched = now
        existing.bounds = window.bounds

        guard let previousHash = existing.lastSampleHash else {
            existing.lastSampleHash = hash
            existing.lastSampleAt = now
            existing.lastMotionAt = now
            memory[window.windowID] = existing
            return .wait(.visuallyUnstable)
        }

        let motion = FrameFingerprint.delta(previousHash, hash)
        existing.lastSampleHash = hash
        existing.lastSampleAt = now
        if motion > contentMotionEpsilon {
            existing.lastMotionAt = now
            memory[window.windowID] = existing
            return .wait(.visuallyUnstable)
        }

        let stableFor = now.timeIntervalSince(existing.lastMotionAt)
        let ocrDelta = existing.lastOCRHash.map { FrameFingerprint.delta($0, hash) } ?? 1
        if let denial = OCRTriggerPolicy.frameAllows(
            stableFor: stableFor,
            perceptualDelta: ocrDelta,
            minimumStability: minimumStability,
            minimumDelta: minimumDelta
        ) {
            memory[window.windowID] = existing
            return .wait(denial)
        }
        let previousTiles = existing.ocrTiles
        memory[window.windowID] = existing
        return .recognize(delta: ocrDelta, previousTiles: previousTiles)
    }

    private func rememberOCR(windowID: UInt32, hash: UInt64, tiles: [UInt8], now: Date) {
        lock.lock()
        memory[windowID]?.lastOCRHash = hash
        memory[windowID]?.ocrTiles = tiles
        memory[windowID]?.lastSampleHash = hash
        memory[windowID]?.lastSampleAt = now
        memory[windowID]?.touched = now
        lock.unlock()
    }

    private func noteSampleTime(windowID: UInt32, now: Date) {
        lock.lock()
        memory[windowID]?.lastSampleAt = now
        memory[windowID]?.touched = now
        lock.unlock()
    }

    private func currentConfiguration() -> Configuration {
        lock.lock()
        defer { lock.unlock() }
        return configuration
    }

    private func beginAttempt(_ windowID: UInt32) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        if inFlight.contains(windowID) { return false }
        inFlight.insert(windowID)
        return true
    }

    private func endAttempt(_ windowID: UInt32) {
        lock.lock()
        inFlight.remove(windowID)
        lock.unlock()
    }

    // MARK: - Capture

    private func capture(_ window: TrackedWindow) async throws -> CGImage {
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        guard let scWindow = content.windows.first(where: { $0.windowID == window.windowID }) else {
            throw CaptureProblem.windowNotFound
        }
        let filter = SCContentFilter(desktopIndependentWindow: scWindow)
        let configuration = SCStreamConfiguration()
        let scale = min(2, max(1, backingScale(displayID: window.displayID)))
        var width = max(2, Int((window.bounds.width * scale).rounded()))
        var height = max(2, Int((window.bounds.height * scale).rounded()))
        let edge = max(width, height)
        if edge > 1600 {
            let ratio = 1600.0 / Double(edge)
            width = max(2, Int((Double(width) * ratio).rounded()))
            height = max(2, Int((Double(height) * ratio).rounded()))
        }
        configuration.width = width
        configuration.height = height
        configuration.showsCursor = false
        configuration.captureResolution = .nominal
        return try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: configuration)
    }

    private func recognize(_ image: CGImage) -> String? {
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .accurate
        request.usesLanguageCorrection = true
        request.revision = VNRecognizeTextRequest.currentRevision
        let handler = VNImageRequestHandler(cgImage: image, orientation: .up, options: [:])
        do {
            try handler.perform([request])
        } catch {
            return nil
        }
        let lines = (request.results ?? []).compactMap { observation -> String? in
            observation.topCandidates(1).first?.string
        }
        return lines.joined(separator: "\n")
    }

    private func backingScale(displayID: UInt32) -> Double {
        let read = { () -> Double in
            let key = NSDeviceDescriptionKey(rawValue: "NSScreenNumber")
            for screen in NSScreen.screens {
                if let number = screen.deviceDescription[key] as? NSNumber, number.uint32Value == displayID {
                    return Double(screen.backingScaleFactor)
                }
            }
            return Double(NSScreen.main?.backingScaleFactor ?? 2)
        }
        if Thread.isMainThread { return read() }
        return DispatchQueue.main.sync(execute: read)
    }

    private static func failure(from error: Error) -> VisionOCRFailure {
        if error is CaptureProblem { return .windowNotFound }
        let nsError = error as NSError
        let description = nsError.localizedDescription.lowercased()
        let domain = nsError.domain.lowercased()
        if domain.contains("screencapture") && (nsError.code == -3801 || nsError.code == -3802) {
            return .screenRecordingDenied
        }
        if description.contains("permission") || description.contains("declined") || description.contains("not authorized") || description.contains("screen recording") {
            return .screenRecordingDenied
        }
        return .captureFailed
    }

    private enum CaptureProblem: Error {
        case windowNotFound
    }
}

@available(macOS 14.0, *)
private struct FrameMemory {
    var bounds: WindowBounds
    var lastSampleAt: Date?
    var lastSampleHash: UInt64?
    var lastMotionAt: Date
    var lastOCRHash: UInt64?
    var ocrTiles: [UInt8]?
    var touched: Date
}

/// Owns the only pixel copy. `releasePixels` overwrites the buffer before the
/// object is released; `deinit` overwrites it again. The screenshot is never
/// encoded to a file.
@available(macOS 14.0, *)
private final class VolatileFrame {
    private let buffer: UnsafeMutableRawPointer
    private let byteCount: Int
    private var owned: CGImage?

    init?(source: CGImage, maxSide: Int) {
        let sourceWidth = source.width
        let sourceHeight = source.height
        guard sourceWidth > 0, sourceHeight > 0 else { return nil }
        let scale = min(1, Double(maxSide) / Double(max(sourceWidth, sourceHeight)))
        let width = max(2, Int((Double(sourceWidth) * scale).rounded(.down)))
        let height = max(2, Int((Double(sourceHeight) * scale).rounded(.down)))
        let bytesPerRow = width * 4
        let byteCount = bytesPerRow * height
        guard byteCount > 0, byteCount < 32_000_000 else { return nil }
        let buffer = UnsafeMutableRawPointer.allocate(byteCount: byteCount, alignment: 64)
        memset(buffer, 0, byteCount)
        guard let context = CGContext(
            data: buffer,
            width: width,
            height: height,
            bitsPerComponent: 8,
            bytesPerRow: bytesPerRow,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ) else {
            memset(buffer, 0, byteCount)
            buffer.deallocate()
            return nil
        }
        context.interpolationQuality = .medium
        context.draw(source, in: CGRect(x: 0, y: 0, width: width, height: height))
        guard let image = context.makeImage() else {
            memset(buffer, 0, byteCount)
            buffer.deallocate()
            return nil
        }
        self.buffer = buffer
        self.byteCount = byteCount
        self.owned = image
    }

    var image: CGImage? { owned }

    func releasePixels() {
        owned = nil
        memset(buffer, 0, byteCount)
    }

    deinit {
        owned = nil
        memset(buffer, 0, byteCount)
        buffer.deallocate()
    }
}

@available(macOS 14.0, *)
private enum FrameFingerprint {
    static func delta(_ lhs: UInt64, _ rhs: UInt64) -> Double {
        Double((lhs ^ rhs).nonzeroBitCount) / 64.0
    }

    static func dHash(_ image: CGImage?) -> UInt64? {
        guard let image, let pixels = grayscale(image, width: 9, height: 8), pixels.count == 72 else { return nil }
        var hash: UInt64 = 0
        var bit = 0
        for y in 0..<8 {
            let row = y * 9
            for x in 0..<8 {
                if pixels[row + x] > pixels[row + x + 1] {
                    hash |= UInt64(1) << UInt64(bit)
                }
                bit += 1
            }
        }
        return hash
    }

    static func tiles(_ image: CGImage?) -> [UInt8]? {
        guard let image, let pixels = grayscale(image, width: 32, height: 32), pixels.count == 1024 else { return nil }
        var means = [UInt8](repeating: 0, count: 64)
        for tileY in 0..<8 {
            for tileX in 0..<8 {
                var sum = 0
                for y in 0..<4 {
                    for x in 0..<4 {
                        sum += Int(pixels[(tileY * 4 + y) * 32 + tileX * 4 + x])
                    }
                }
                means[tileY * 8 + tileX] = UInt8(sum / 16)
            }
        }
        return means
    }

    static func crop(_ image: CGImage?, previous: [UInt8]?, current: [UInt8]) -> (image: CGImage?, cropped: Bool) {
        guard let image else { return (nil, false) }
        guard let previous, previous.count == 64, current.count == 64 else { return (image, false) }
        let tiles = 8
        var minX = tiles
        var minY = tiles
        var maxX = -1
        var maxY = -1
        for y in 0..<tiles {
            for x in 0..<tiles {
                let index = y * tiles + x
                if abs(Int(current[index]) - Int(previous[index])) > 12 {
                    minX = min(minX, x)
                    minY = min(minY, y)
                    maxX = max(maxX, x)
                    maxY = max(maxY, y)
                }
            }
        }
        guard maxX >= minX, maxY >= minY else { return (image, false) }
        let tileWidth = max(1, image.width / tiles)
        let tileHeight = max(1, image.height / tiles)
        var rect = CGRect(
            x: minX * tileWidth,
            y: minY * tileHeight,
            width: (maxX - minX + 1) * tileWidth,
            height: (maxY - minY + 1) * tileHeight
        )
        rect = rect.intersection(CGRect(x: 0, y: 0, width: image.width, height: image.height))
        let fraction = (rect.width * rect.height) / CGFloat(max(1, image.width * image.height))
        if fraction >= 0.9 || rect.width < 8 || rect.height < 8 {
            return (image, false)
        }
        return (image.cropping(to: rect) ?? image, true)
    }

    private static func grayscale(_ image: CGImage, width: Int, height: Int) -> [UInt8]? {
        var pixels = [UInt8](repeating: 0, count: width * height)
        let drew = pixels.withUnsafeMutableBytes { raw -> Bool in
            guard let base = raw.baseAddress else { return false }
            guard let context = CGContext(
                data: base,
                width: width,
                height: height,
                bitsPerComponent: 8,
                bytesPerRow: width,
                space: CGColorSpaceCreateDeviceGray(),
                bitmapInfo: CGImageAlphaInfo.none.rawValue
            ) else { return false }
            context.interpolationQuality = .low
            context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
            return true
        }
        return drew ? pixels : nil
    }
}
