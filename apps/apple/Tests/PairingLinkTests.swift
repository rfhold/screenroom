import Foundation

@main
struct PairingLinkTests {
    static func main() {
        let code = "A012-B3CF"
        let secure = "https://screenroom.example/signin"
        for address in [secure, "https://screenroom.example:443/signin", "http://localhost:5173/signin",
                        "http://127.0.0.1/signin", "http://[::1]:5173/signin"] {
            precondition(PairingLink.payload(address: address, code: code) == "\(address)#pair=\(code)")
        }
        for address in ["http://screenroom.example/signin", "http://localhost.example/signin",
                        "https://name:secret@example.com/signin", "https:///signin", "https://example.com:65536/signin",
                        "https://example.com:/signin", "https://example.com/%73ignin", "https://example.com/a/../signin",
                        "file:///signin", "/signin", secure + "/", secure + "?transaction=secret", secure + "#token=secret"] {
            precondition(PairingLink.payload(address: address, code: code) == nil)
        }
        for invalid in ["", "ABCD1234", "ABCD-1Z34", "ＡBCD-1234", "ABCD-1234\n", code + "&token=secret"] {
            precondition(PairingLink.payload(address: secure, code: invalid) == nil)
        }
        print("Pairing link checks passed.")
    }
}
