import Foundation
#if os(macOS)
import AppKit
#endif

public enum ObsidianDeepLink {
    /// `obsidian://open?vault=Notes&file=Concepts/Foo.md`
    public static func url(vaultPath: String?, relativeFile: String) -> URL? {
        let file = relativeFile.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        guard !file.isEmpty else { return nil }
        var components = URLComponents()
        components.scheme = "obsidian"
        components.host = "open"
        var items: [URLQueryItem] = []
        if let vaultPath {
            let name = URL(fileURLWithPath: vaultPath).lastPathComponent
            if !name.isEmpty {
                items.append(URLQueryItem(name: "vault", value: name))
            }
        }
        items.append(URLQueryItem(name: "file", value: file))
        components.queryItems = items
        return components.url
    }

    @MainActor
    @discardableResult
    public static func openInObsidian(vaultPath: String?, relativeFile: String) -> Bool {
        guard let url = url(vaultPath: vaultPath, relativeFile: relativeFile) else {
            return false
        }
        #if os(macOS)
        return NSWorkspace.shared.open(url)
        #else
        return false
        #endif
    }
}
