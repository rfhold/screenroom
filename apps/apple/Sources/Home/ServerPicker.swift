import SwiftUI

struct ServerPicker: View {
    let session: AppleSession
    @State private var address = ""
    @State private var removing: String?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: ScreenroomTheme.gap) {
                DotGlyph(symbol: "play.fill", size: 66)
                Text(session.servers.addresses.isEmpty ? "Connect to Screenroom" : "Servers")
                    .font(ScreenroomTheme.heading).accessibilityAddTraits(.isHeader)
                ForEach(session.servers.addresses, id: \.self) { server in
                    HStack {
                        AccountRow(server, session.endpoint == server ? "checkmark.circle.fill" : "server.rack") {
                            session.updateServer(server)
                        }
                        Button { removing = server } label: { Image(systemName: "trash") }
                            .accessibilityLabel("Remove \(server)")
                            .buttonStyle(DotButtonStyle(kind: .tab))
                    }
                }
                Text("Server address").font(ScreenroomTheme.body.weight(.semibold))
                TextField("screenroom.example.com", text: $address)
                    .accessibilityLabel("Server address")
                    .accessibilityIdentifier("server.address")
                    .autocorrectionDisabled()
                    #if !os(macOS)
                    .textInputAutocapitalization(.never)
                    .keyboardType(.URL)
                    #endif
                    #if !os(tvOS)
                    .textFieldStyle(.roundedBorder)
                    #endif
                    .onSubmit { connect() }
                if !session.message.isEmpty {
                    Text(session.message).foregroundStyle(ScreenroomTheme.error)
                        .accessibilityIdentifier("server.error")
                }
                if !session.storageWarning.isEmpty { Text(session.storageWarning) }
                Button("Connect", action: connect)
                    .accessibilityIdentifier("server.connect")
                    .buttonStyle(DotButtonStyle(kind: .primary))
                    .disabled(address.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                if let current = session.endpoint {
                    Button("Back to sign-in") { session.updateServer(current) }
                }
            }
            .frame(maxWidth: 560 * ScreenroomTheme.scale, alignment: .leading)
            .padding(ScreenroomTheme.inset)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(ScreenroomTheme.content.ignoresSafeArea())
        .preferredColorScheme(.dark)
        .buttonStyle(DotButtonStyle())
        .font(ScreenroomTheme.body)
        .foregroundStyle(ScreenroomTheme.text)
        .alert("Remove server?", isPresented: Binding(get: { removing != nil }, set: {
            if !$0 { removing = nil }
        }), presenting: removing) { server in
            Button("Remove", role: .destructive) { session.updateServer(server, remove: true) }
            Button("Cancel", role: .cancel) {}
        } message: { server in Text("Remove \(server) from this device?") }
        #if os(macOS) || os(tvOS)
        .onExitCommand { if let current = session.endpoint { session.updateServer(current) } }
        #endif
    }

    private func connect() {
        if !address.isEmpty { session.updateServer(address) }
    }
}
