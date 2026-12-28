import Foundation
import Security

protocol LoginStorage {
    func read() throws -> Data?
    func save(_ data: Data) throws
    func remove() throws
}

private struct DeviceKeychain: LoginStorage {
    private var query: [String: Any] {
        var attributes: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: "tv.screenroom.login.v1",
            kSecAttrAccount as String: "active",
            kSecAttrSynchronizable as String: false
        ]
        #if os(macOS)
        attributes[kSecUseDataProtectionKeychain as String] = true
        #endif
        return attributes
    }

    func read() throws -> Data? {
        var request = query
        request[kSecReturnData as String] = true
        var result: CFTypeRef?
        let status = SecItemCopyMatching(request as CFDictionary, &result)
        if status == errSecItemNotFound { return nil }
        guard status == errSecSuccess, let data = result as? Data else { throw CocoaError(.fileReadUnknown) }
        return data
    }

    func save(_ data: Data) throws {
        var item = query
        item[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        item[kSecValueData as String] = data
        guard SecItemAdd(item as CFDictionary, nil) == errSecSuccess else { throw CocoaError(.fileWriteUnknown) }
    }

    func remove() throws {
        let status = SecItemDelete(query as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else { throw CocoaError(.fileWriteUnknown) }
    }
}

@MainActor
struct LoginMemory {
    struct Login: Codable {
        let server: String
        let userID: String
        let token: String
        var nonce = UUID()

        func matches(_ id: String?, enabled: Bool) -> Bool {
            enabled && id == userID && !userID.isEmpty && !token.isEmpty
        }
    }

    private let marker = "screenroom.login.nonce.v1"
    private let defaults: UserDefaults
    private let storage: any LoginStorage

    init(storage: any LoginStorage, defaults: UserDefaults) {
        self.storage = storage
        self.defaults = defaults
    }

    static func device(override: String? = Servers.overrideAddress,
                       namespace: String? = Servers.launchValue("SCREENROOM_E2E_SETTINGS_NAMESPACE")) -> Self? {
        guard override == nil, namespace == nil else { return nil }
        return Self(storage: DeviceKeychain(), defaults: .standard)
    }

    static func rejected(_ error: Error) -> Bool {
        guard let error = error as? ClientError, case .Rpc(let code, _) = error else { return false }
        return code == 16 || code == 7
    }

    func restore(server: String) throws -> Login? {
        guard let nonce = defaults.string(forKey: marker) else { return nil }
        guard let data = try storage.read(),
              let login = try? JSONDecoder().decode(Login.self, from: data),
              login.nonce.uuidString == nonce, login.server == server, Servers.origin(server) == server,
              login.matches(login.userID, enabled: true) else {
            try clear()
            return nil
        }
        return login
    }

    func remember(_ login: Login) throws {
        try clear()
        guard Servers.origin(login.server) == login.server, login.matches(login.userID, enabled: true)
        else { throw CocoaError(.fileWriteUnknown) }
        try storage.save(JSONEncoder().encode(login))
        defaults.set(login.nonce.uuidString, forKey: marker)
        guard defaults.string(forKey: marker) == login.nonce.uuidString else {
            try clear()
            throw CocoaError(.fileWriteUnknown)
        }
    }

    func clear() throws {
        // A failed Keychain delete must never reactivate a previous account.
        defaults.removeObject(forKey: marker)
        try storage.remove()
    }
}
