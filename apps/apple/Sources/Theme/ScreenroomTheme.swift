import SwiftUI

enum ScreenroomTheme {
    private static func rgb(_ hex: UInt32) -> Color {
        Color(red: Double(hex >> 16) / 255, green: Double((hex >> 8) & 255) / 255, blue: Double(hex & 255) / 255)
    }

    static let content = Color.black
    static let surface = rgb(0x09090B)
    static let raised = rgb(0x111114)
    static let hover = rgb(0x17181B)
    static let hairline = rgb(0x1C1D20)
    static let text = rgb(0xC4C7CD)
    static let bright = rgb(0xF1F3F7)
    static let muted = rgb(0x959AA2)
    static let cream = rgb(0xFAF5EB)
    static let status = rgb(0xB3C7E6)
    static let error = rgb(0xFF7A69)

    #if os(tvOS)
    static let scale: CGFloat = 1.4
    static let posterWidth: CGFloat = 217
    static let wideWidth: CGFloat = 430
    static let inset: CGFloat = 36
    static let controlSize: CGFloat = 64
    static let detailPosterWidth: CGFloat = 240
    static let detailMaxWidth: CGFloat = 1600
    static let personWidth: CGFloat = 180
    static let heading = Font.system(size: 46, weight: .semibold)
    static let section = Font.system(size: 30, weight: .semibold)
    static let body = Font.system(size: 24)
    static let caption = Font.system(size: 21)
    #else
    static let scale: CGFloat = 1
    static let posterWidth: CGFloat = 160
    static let wideWidth: CGFloat = 304
    static let inset: CGFloat = 24
    static let controlSize: CGFloat = 44
    static let detailPosterWidth: CGFloat = 200
    static let detailMaxWidth: CGFloat = 1120
    static let personWidth: CGFloat = 140
    static let heading = Font.largeTitle.weight(.semibold)
    static let section = Font.title2.weight(.semibold)
    static let body = Font.body
    static let caption = Font.subheadline
    #endif
    static func railWidth(_ expanded: Bool) -> CGFloat { (expanded ? 272 : 96) * scale }
    static let radius = 14 * scale
}

struct SelectionDot: View {
    var body: some View {
        Circle().fill(ScreenroomTheme.cream)
            .frame(width: 8 * ScreenroomTheme.scale, height: 8 * ScreenroomTheme.scale)
            .accessibilityHidden(true)
    }
}

struct DotField: View {
    var body: some View {
        Canvas { context, size in
            let step = 6 * ScreenroomTheme.scale
            let radius = step / 6
            let extent = min(size.width, 280 * ScreenroomTheme.scale)
            var dots = Path()
            for x in stride(from: step / 2, to: extent, by: step) {
                for y in stride(from: step / 2, to: size.height, by: step) {
                    dots.addEllipse(in: CGRect(x: x - radius, y: y - radius, width: 2 * radius, height: 2 * radius))
                }
            }
            context.fill(dots, with: .linearGradient(
                Gradient(colors: [ScreenroomTheme.cream.opacity(0.46), ScreenroomTheme.cream.opacity(0)]),
                startPoint: .zero, endPoint: CGPoint(x: extent, y: 0)))
        }
        .background(ScreenroomTheme.raised)
        .allowsHitTesting(false).accessibilityHidden(true)
    }
}

struct DotButtonStyle: ButtonStyle {
    enum Kind { case action, primary, navigation, row, link, transport, play }
    var kind: Kind = .action
    var selected = false
    @Environment(\.isFocused) private var focused
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        let plated = kind == .action || kind == .primary
        let transport = kind == .transport || kind == .play
        let accented = kind == .primary || kind == .play
        let outline = focused && kind != .navigation && kind != .row
        let shape = RoundedRectangle(cornerRadius: transport ? 64 : (kind == .row ? 10 : 16) * ScreenroomTheme.scale)
        let color = focused || selected || accented ? ScreenroomTheme.cream :
            kind == .navigation || kind == .link ? ScreenroomTheme.muted :
            kind == .row ? ScreenroomTheme.text : ScreenroomTheme.bright
        configuration.label
            .font(ScreenroomTheme.body.weight(accented ? .semibold : .medium))
            .padding(.horizontal, plated ? 16 : kind == .link ? 10 : 0)
            .frame(minHeight: transport ? 0 : ScreenroomTheme.controlSize)
            .foregroundStyle(color)
            .contentShape(shape)
            .background {
                if focused {
                    DotField().clipShape(shape)
                } else {
                    shape.fill(configuration.isPressed ? ScreenroomTheme.hover :
                        plated ? ScreenroomTheme.surface : kind == .play ? Color.black.opacity(0.4) : .clear)
                }
            }
            .overlay {
                shape.strokeBorder(outline ? ScreenroomTheme.cream.opacity(0.85) :
                    accented ? ScreenroomTheme.cream.opacity(0.35) : plated ? ScreenroomTheme.hairline : .clear,
                    lineWidth: outline ? 2 : 1).allowsHitTesting(false)
            }
            .opacity(!enabled && !selected ? 0.55 : configuration.isPressed ? 0.75 : 1)
            .focusEffectDisabled()
    }
}

struct DotLevel: View {
    let fraction: Double

    static func lit(_ count: Int, fraction: Double) -> Int {
        guard count > 0, fraction.isFinite, fraction > 0 else { return 0 }
        guard fraction < 1 else { return count }
        return max(1, min(count - 1, Int((Double(count) * fraction).rounded())))
    }

    var body: some View {
        let pitch = 5 * ScreenroomTheme.scale
        Canvas { context, size in
            let count = Int(size.width / pitch)
            let lit = Self.lit(count, fraction: fraction)
            var on = Path(), off = Path()
            for i in 0..<count {
                let r = pitch * (i < lit ? 0.36 : 0.28)
                let dot = CGRect(x: (CGFloat(i) + 0.5) * pitch - r, y: size.height / 2 - r, width: 2 * r, height: 2 * r)
                if i < lit { on.addEllipse(in: dot) } else { off.addEllipse(in: dot) }
            }
            context.fill(on, with: .color(ScreenroomTheme.status))
            context.fill(off, with: .color(ScreenroomTheme.muted.opacity(0.5)))
        }
        .frame(height: pitch)
        .accessibilityElement(children: .ignore)
        .accessibilityValue(Text(fraction, format: .percent.precision(.fractionLength(0))))
    }
}

struct DotActivity: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var sweeping = false
    var body: some View {
        HStack(spacing: 3) {
            ForEach(0..<9) { _ in
                Circle().frame(width: 4 * ScreenroomTheme.scale, height: 4 * ScreenroomTheme.scale)
            }
        }
        .foregroundStyle(ScreenroomTheme.status)
        .mask {
            if reduceMotion {
                Color.white
            } else {
                LinearGradient(colors: [.white.opacity(0.25), .white, .white.opacity(0.25)],
                    startPoint: UnitPoint(x: sweeping ? 0.5 : -0.5, y: 0),
                    endPoint: UnitPoint(x: sweeping ? 1.5 : 0.5, y: 0))
                    .animation(.easeInOut(duration: 1.4).repeatForever(), value: sweeping)
            }
        }
        .onAppear { sweeping = true }
    }
}

struct LoadingLabel: View {
    let text: String
    init(_ text: String) { self.text = text }
    var body: some View {
        HStack(spacing: 12) {
            DotActivity().accessibilityHidden(true)
            Text(text).font(ScreenroomTheme.caption).foregroundStyle(ScreenroomTheme.status)
        }.accessibilityElement(children: .combine)
    }
}
