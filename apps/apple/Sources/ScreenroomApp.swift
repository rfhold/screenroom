import SwiftUI

@main
struct ScreenroomApp: App {
    @State private var session: AppleSession

    init() {
        #if !DEBUG
        #if os(iOS)
        let platform = "ios"
        #elseif os(tvOS)
        let platform = "tvos"
        #else
        let platform = "macos"
        #endif
        let environment = Bundle.main.object(forInfoDictionaryKey: "ScreenroomTelemetryEnvironment") as? String ?? "production"
        _ = initializeClientTelemetry(platform: platform, environment: environment)
        #endif
        _session = State(initialValue: AppleSession())
    }

    var body: some Scene {
        #if os(macOS)
        Window("Screenroom", id: "screenroom") {
            AccountRoot(session: session)
                .frame(minWidth: 320, minHeight: 480)
        }
        .defaultSize(width: 1200, height: 850)
        #else
        WindowGroup {
            AccountRoot(session: session)
        }
        #endif
    }
}
