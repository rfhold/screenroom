import Foundation

@main
struct EndpointPolicyTests {
    @MainActor
    static func main() async {
        let allowed = ProcessInfo.processInfo.environment["EXPECT_ENDPOINT_ALLOWED"] == "1"
        let store = CatalogStore()
        let suite = "ServerTests-\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        do {
            var saved = try Servers.read(from: defaults)
            precondition(saved.addresses.isEmpty && saved.selected == nil)
            saved = try saved.updating(" First.Example:443/ ", remove: false, in: defaults)
            saved = try saved.updating("https://first.example", remove: false, in: defaults)
            saved = try Servers().updating("second.example:9443", remove: false, in: defaults)
            let loaded = try Servers.read(from: defaults)
            precondition(loaded == saved && saved.addresses.count == 2 && saved.selected == "https://second.example:9443")
            saved = try saved.updating("second.example:9443", remove: true, in: defaults)
            precondition(saved.selected == nil && saved.addresses == ["https://first.example"])
            saved = try saved.updating("first.example", remove: true, in: defaults)
            precondition(saved.selected == nil && saved.addresses.isEmpty)
        } catch { preconditionFailure("Could not persist test server list") }
        for invalid in ["", "https://", "host:", "host:0", "host:65536", "host:99999999999999999999999999999",
                        "user@host", "https://host/path", "host?query", "host#fragment", "host\\other",
                        "127.1", "https://ho%73t", "http://example.org", "ftp://example.org"] {
            precondition(Servers.origin(invalid) == nil, "Accepted \(invalid)")
        }
        precondition(Servers.origin("[0:0:0:0:0:0:0:1]") == "https://[::1]")
        precondition(Servers.settingsBase("old", endpoint: "https://preview-screenroom.holdenitdown.net") == "old")
        precondition(Servers.settingsBase("old", endpoint: "https://other.example") != "old")
        precondition((store.client != nil) == allowed, "Unexpected endpoint policy result")
        if !allowed {
            precondition(!store.error.isEmpty)
            await store.load(screen: "Home", library: "All libraries", itemID: nil)
            precondition(!store.error.isEmpty && !store.loading && store.rows.isEmpty)
        }
        print("Endpoint policy passed")
    }
}
