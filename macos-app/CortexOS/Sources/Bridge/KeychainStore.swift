import Foundation
#if os(macOS)
import Security
#endif

/// BYOK provider keys live in the login keychain. They are never written to disk.
public enum KeychainStore {
    #if os(macOS)
    public static func saveAPIKey(_ key: String, provider: CloudProvider) throws {
        let trimmed = key.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            throw CortexCoreError.keychain(errSecParam)
        }
        let data = Data(trimmed.utf8)
        let query = baseQuery(provider)
        let attributes: [String: Any] = [
            kSecValueData as String: data,
            kSecAttrAccessible as String: kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
            kSecAttrLabel as String: "Cortex OS \(provider.displayName) API key"
        ]
        let existing = SecItemCopyMatching(query as CFDictionary, nil)
        if existing == errSecSuccess {
            let updated = SecItemUpdate(query as CFDictionary, attributes as CFDictionary)
            guard updated == errSecSuccess else {
                throw CortexCoreError.keychain(updated)
            }
            return
        }
        var add = query
        for (field, value) in attributes {
            add[field] = value
        }
        let added = SecItemAdd(add as CFDictionary, nil)
        if added == errSecDuplicateItem {
            let updated = SecItemUpdate(query as CFDictionary, attributes as CFDictionary)
            guard updated == errSecSuccess else {
                throw CortexCoreError.keychain(updated)
            }
            return
        }
        guard added == errSecSuccess else {
            throw CortexCoreError.keychain(added)
        }
    }

    public static func loadAPIKey(provider: CloudProvider) throws -> String? {
        var query = baseQuery(provider)
        query[kSecReturnData as String] = kCFBooleanTrue
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var item: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &item)
        if status == errSecItemNotFound {
            return nil
        }
        guard status == errSecSuccess else {
            throw CortexCoreError.keychain(status)
        }
        guard let data = item as? Data else {
            return nil
        }
        let value = String(data: data, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines)
        if value?.isEmpty == true {
            return nil
        }
        return value
    }

    public static func deleteAPIKey(provider: CloudProvider) throws {
        let status = SecItemDelete(baseQuery(provider) as CFDictionary)
        if status == errSecSuccess || status == errSecItemNotFound {
            return
        }
        throw CortexCoreError.keychain(status)
    }

    public static func hasAPIKey(provider: CloudProvider) -> Bool {
        guard let key = try? loadAPIKey(provider: provider) else {
            return false
        }
        return !key.isEmpty
    }

    private static func baseQuery(_ provider: CloudProvider) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: CortexIdentity.keychainService,
            kSecAttrAccount as String: provider.rawValue
        ]
    }
    #else
    public static func saveAPIKey(_ key: String, provider: CloudProvider) throws {
        throw CortexCoreError.keychain(-1)
    }

    public static func loadAPIKey(provider: CloudProvider) throws -> String? {
        throw CortexCoreError.keychain(-1)
    }

    public static func deleteAPIKey(provider: CloudProvider) throws {
        throw CortexCoreError.keychain(-1)
    }

    public static func hasAPIKey(provider: CloudProvider) -> Bool {
        false
    }
    #endif
}
