import SwiftUI

struct AccountNotice: View {
    @Environment(AppleSession.self) private var session

    var body: some View {
        if !session.notice.isEmpty {
            Label(session.notice, systemImage: "checkmark.circle.fill")
                .font(ScreenroomTheme.body).foregroundStyle(ScreenroomTheme.cream)
                .padding().background(ScreenroomTheme.hover, in: Capsule()).padding()
                .allowsHitTesting(false)
        }
    }
}

struct AccountRow: View {
    let title: String
    let icon: String
    let detail: String
    let action: () -> Void

    init(_ title: String, _ icon: String, detail: String = "", action: @escaping () -> Void) {
        self.title = title
        self.icon = icon
        self.detail = detail
        self.action = action
    }

    var body: some View {
        Button(action: action) {
            HStack(spacing: 12) {
                Image(systemName: icon).frame(width: 24 * ScreenroomTheme.scale).accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 4) {
                    Text(title)
                    if !detail.isEmpty {
                        Text(detail).font(ScreenroomTheme.caption).foregroundStyle(ScreenroomTheme.muted)
                    }
                }.multilineTextAlignment(.leading)
                Spacer(minLength: 4)
                Image(systemName: "chevron.right").font(ScreenroomTheme.caption).accessibilityHidden(true)
            }
            .padding(.horizontal, 12).padding(.vertical, 8).contentShape(Rectangle())
        }.buttonStyle(DotButtonStyle(kind: .row))
    }
}

struct AccountSheet<Content: View>: View {
    @Environment(\.dismiss) private var dismiss
    @Environment(AppleSession.self) private var session
    let title: String
    var close = "Cancel"
    @ViewBuilder let content: () -> Content

    var body: some View {
        VStack(spacing: ScreenroomTheme.gap) {
            HStack {
                Text(title).font(ScreenroomTheme.section).accessibilityAddTraits(.isHeader)
                Spacer()
                Button(close, role: .cancel) { dismiss() }
            }
            ScrollView {
                VStack(alignment: .leading, spacing: ScreenroomTheme.gap) { content() }
                    .frame(maxWidth: .infinity, alignment: .leading).padding(8)
            }
            if session.busy { LoadingLabel("Updating…") }
            if !session.message.isEmpty { Text(session.message).foregroundStyle(ScreenroomTheme.error) }
            AccountNotice()
        }
        .disabled(session.busy)
        .interactiveDismissDisabled(session.busy)
        .font(ScreenroomTheme.body).foregroundStyle(ScreenroomTheme.text)
        .buttonStyle(DotButtonStyle()).preferredColorScheme(.dark)
        .padding(ScreenroomTheme.inset)
        .frame(maxWidth: 600 * ScreenroomTheme.scale)
        #if os(macOS)
        .frame(width: 560, height: 520)
        #endif
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(ScreenroomTheme.content.ignoresSafeArea())
    }
}

struct AccountField: View {
    let label: String
    @Binding var text: String

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(label).font(ScreenroomTheme.caption).foregroundStyle(ScreenroomTheme.muted)
                .accessibilityHidden(true)
            TextField(label, text: $text)
                .autocorrectionDisabled()
                #if !os(tvOS)
                .textFieldStyle(.roundedBorder)
                #endif
        }
    }
}

struct AccountEdit: View {
    @Environment(\.dismiss) private var dismiss
    let title: String
    let label: String
    var submit = "Save"
    var hint = ""
    var optional = false
    @State var text = ""
    let save: @MainActor (String) async -> Bool

    var body: some View {
        AccountSheet(title: title) {
            if !hint.isEmpty { Text(hint) }
            AccountField(label: label, text: $text).privacySensitive()
            let value = text.trimmingCharacters(in: .whitespacesAndNewlines)
            Button(submit) {
                Task { if await save(value) { dismiss() } }
            }
            .disabled(optional ? value.count > 300 : value.isEmpty)
            .buttonStyle(DotButtonStyle(kind: .primary))
            if optional && value.count > 300 {
                Text("Use at most 300 characters.").foregroundStyle(ScreenroomTheme.error)
            }
        }
    }
}
