import Foundation
import Network

struct Servers: Codable, Equatable {
    private(set) var addresses: [String] = []
    private(set) var selected: String?

    static func launchValue(_ name: String) -> String? {
        let args = ProcessInfo.processInfo.arguments
        if let index = args.firstIndex(of: "--\(name)") {
            return args.indices.contains(index + 1) ? args[index + 1] : ""
        }
        return ProcessInfo.processInfo.environment[name]
    }

    static var overrideAddress: String? {
        guard let raw = launchValue("SCREENROOM_API_ENDPOINT") else { return nil }
        return raw.contains("://") ? origin(raw) ?? "" : ""
    }

    static func settingsBase(_ base: String, endpoint: String) -> String {
        // Only the former default origin retains its pre-selection account namespace.
        endpoint == "https://preview-screenroom.holdenitdown.net" ? base : "\(base)|\(endpoint)"
    }
    private static var key: String {
        "screenroom.servers.v1." + (launchValue("SCREENROOM_E2E_SETTINGS_NAMESPACE") ?? "default")
    }

    static func origin(_ input: String) -> String? {
        let address = input.trimmingCharacters(in: .whitespacesAndNewlines)
        let raw = address.contains("://") ? address : "https://" + address
        guard raw.utf8.count <= 300, !raw.contains("%"), !raw.contains("\\"),
              let url = URLComponents(string: raw, encodingInvalidCharacters: false),
              let scheme = url.scheme?.lowercased(), let host = url.host?.lowercased(),
              !host.isEmpty, host.utf8.count <= 253,
              url.user == nil, url.password == nil, url.query == nil, url.fragment == nil,
              url.path.isEmpty || url.path == "/",
              (1...65535).contains(url.port ?? 443) else { return nil }
        let authority = raw.dropFirst(scheme.count + 3).dropLast(url.path.count).lowercased()
        guard authority == host + (url.port.map { ":\($0)" } ?? "") else { return nil }
        if scheme != "https" {
            #if DEBUG
            guard scheme == "http", ["127.0.0.1", "localhost", "[::1]"].contains(host) else { return nil }
            #else
            return nil
            #endif
        }
        var canonical = host
        if host.hasPrefix("[") && host.hasSuffix("]") {
            guard let ip = IPv6Address(String(host.dropFirst().dropLast())) else { return nil }
            canonical = "[\(ip.debugDescription)]"
        } else {
            let labels = host.split(separator: ".", omittingEmptySubsequences: false)
            guard labels.allSatisfy({ label in
                (1...63).contains(label.count) && label.first != "-" && label.last != "-" &&
                label.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "-") }
            }) else { return nil }
            if let last = labels.last, last.allSatisfy(\.isNumber) || last.hasPrefix("0x") {
                guard IPv4Address(host)?.rawValue.map({ String($0) }).joined(separator: ".") == host else { return nil }
            }
        }
        let port = url.port.flatMap { $0 == (scheme == "https" ? 443 : 80) ? nil : ":\($0)" } ?? ""
        return "\(scheme)://\(canonical)\(port)"
    }

    static func read(from defaults: UserDefaults = .standard) throws -> Servers {
        guard let data = defaults.data(forKey: key) else { return Servers() }
        let saved = try JSONDecoder().decode(Servers.self, from: data)
        guard saved.addresses.count <= 32, Set(saved.addresses).count == saved.addresses.count,
              saved.addresses.allSatisfy({ origin($0) == $0 }),
              saved.selected.map(saved.addresses.contains) ?? true
        else { throw CocoaError(.fileReadCorruptFile) }
        return saved
    }

    @MainActor func updating(_ address: String, remove: Bool, in defaults: UserDefaults = .standard) throws -> Servers {
        guard let origin = Self.origin(address) else { throw URLError(.badURL) }
        var next = try Self.read(from: defaults)
        if remove {
            next.addresses.removeAll { $0 == origin }
            if next.selected == origin { next.selected = nil }
        } else {
            if !next.addresses.contains(origin) {
                guard next.addresses.count < 32 else { throw CocoaError(.fileWriteOutOfSpace) }
                next.addresses.append(origin)
            }
            next.selected = origin
        }
        let data = try JSONEncoder().encode(next)
        defaults.set(data, forKey: Self.key)
        guard defaults.data(forKey: Self.key) == data else { throw CocoaError(.fileWriteUnknown) }
        if remove { next.selected = selected.flatMap { next.addresses.contains($0) ? $0 : nil } }
        return next
    }
}
