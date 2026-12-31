// The computers this device is paired with. Their keys open a computer's
// screen, so they are kept in the keychain, on this device only.

import Foundation
import Security

struct Paired: Codable, Identifiable, Hashable {
    var id: String
    var key: String
    /// The computer's name.
    var host: String
    var address: Address
    /// Its name on the network, which stays when its address changes.
    var service: String?
}

enum Store {
    private static let query: [String: Any] = [
        kSecClass as String: kSecClassGenericPassword,
        kSecAttrService as String: "app.deskspan.screen",
        kSecAttrAccount as String: "computers",
    ]

    static func load() -> [Paired] {
        var q = query
        q[kSecReturnData as String] = true
        var out: AnyObject?
        guard SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess, let data = out as? Data else { return [] }
        return (try? JSONDecoder().decode([Paired].self, from: data)) ?? []
    }

    static func save(_ list: [Paired]) {
        guard let data = try? JSONEncoder().encode(list) else { return }
        let update = SecItemUpdate(query as CFDictionary, [kSecValueData as String: data] as CFDictionary)
        guard update == errSecItemNotFound else {
            if update != errSecSuccess { NSLog("Cannot save the paired computers: %d", update) }
            return
        }
        var q = query
        q[kSecValueData as String] = data
        q[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        let add = SecItemAdd(q as CFDictionary, nil)
        if add != errSecSuccess { NSLog("Cannot save the paired computers: %d", add) }
    }
}
