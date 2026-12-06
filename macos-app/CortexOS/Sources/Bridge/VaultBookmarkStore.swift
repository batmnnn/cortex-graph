import Foundation
#if os(macOS)
import AppKit
#endif

/// Persists the Obsidian vault as a security-scoped bookmark under Application Support.
@MainActor
public final class VaultBookmarkStore {
    public private(set) var vaultURL: URL?
    public private(set) var isAccessing = false
    public private(set) var lastError: String?

    public init() {}

    @discardableResult
    public func restoreAccess() -> URL? {
        let bookmarkURL = CortexPaths.bookmarkURL
        guard FileManager.default.fileExists(atPath: bookmarkURL.path) else {
            return nil
        }
        do {
            let data = try Data(contentsOf: bookmarkURL)
            let resolved = try resolve(data)
            lastError = nil
            return resolved
        } catch {
            lastError = error.localizedDescription
            return nil
        }
    }

    /// Presents `NSOpenPanel` for a vault folder. Cancel returns nil.
    public func chooseVault() throws -> URL? {
        #if os(macOS)
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.canCreateDirectories = true
        panel.allowsMultipleSelection = false
        panel.prompt = "Connect Vault"
        panel.title = "Connect Obsidian Vault"
        panel.message = "Choose an existing Obsidian vault, or create a folder for a new one. Cortex stores a security-scoped bookmark and indexes notes in the background."
        if let vaultURL {
            panel.directoryURL = vaultURL
        }
        guard panel.runModal() == .OK, let url = panel.url else {
            return nil
        }
        try writeBookmark(for: url)
        _ = try resolve(try Data(contentsOf: CortexPaths.bookmarkURL))
        return vaultURL
        #else
        throw CortexCoreError.bookmark("Choosing a vault folder is only available on macOS.")
        #endif
    }

    public func stopAccess() {
        #if os(macOS)
        if isAccessing {
            vaultURL?.stopAccessingSecurityScopedResource()
        }
        #endif
        isAccessing = false
    }

    public func looksLikeVault(_ url: URL) -> Bool {
        FileManager.default.fileExists(atPath: url.appendingPathComponent(".obsidian", isDirectory: true).path)
    }

    private func writeBookmark(for url: URL) throws {
        #if os(macOS)
        try CortexPaths.ensureAppSupport()
        let data = try url.bookmarkData(
            options: [.withSecurityScope],
            includingResourceValuesForKeys: nil,
            relativeTo: nil
        )
        try data.write(to: CortexPaths.bookmarkURL, options: .atomic)
        try FileManager.default.setAttributes(
            [.posixPermissions: 0o600],
            ofItemAtPath: CortexPaths.bookmarkURL.path
        )
        #else
        throw CortexCoreError.bookmark("Security-scoped bookmarks are only available on macOS.")
        #endif
    }

    private func resolve(_ data: Data) throws -> URL {
        #if os(macOS)
        var stale = false
        let url = try URL(
            resolvingBookmarkData: data,
            options: [.withSecurityScope],
            relativeTo: nil,
            bookmarkDataIsStale: &stale
        )
        if stale {
            try writeBookmark(for: url)
        }
        if isAccessing, let current = vaultURL, current != url {
            current.stopAccessingSecurityScopedResource()
            isAccessing = false
        }
        if !isAccessing {
            isAccessing = url.startAccessingSecurityScopedResource()
        }
        vaultURL = url
        if !isAccessing {
            lastError = "The vault bookmark resolved, but macOS did not grant access. Pick the folder again."
        }
        return url
        #else
        throw CortexCoreError.bookmark("Security-scoped bookmarks are only available on macOS.")
        #endif
    }
}
