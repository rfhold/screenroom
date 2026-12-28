import Foundation

enum PairingLink {
    static func payload(address: String, code: String) -> String? {
        guard code.utf8.count == 9, code.utf8.enumerated().allSatisfy({ index, byte in
            index == 4 ? byte == 45 : (48...57).contains(byte) || (65...70).contains(byte)
        }), var url = URLComponents(string: address), url.string == address, !address.contains("%"),
            let host = url.host, !host.isEmpty, !address.hasSuffix(":/signin"),
            url.user == nil, url.password == nil, url.query == nil, url.fragment == nil,
            url.percentEncodedPath == "/signin", url.url != nil,
            (1...65535).contains(url.port ?? 443),
            url.scheme == "https" || (url.scheme == "http" && ["localhost", "127.0.0.1", "[::1]"].contains(host))
        else { return nil }
        url.fragment = "pair=\(code)"
        return url.string
    }
}
