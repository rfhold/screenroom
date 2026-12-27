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
    enum Kind { case action, primary, navigation, row, link, transport, play, tab }
    var kind: Kind = .action
    var selected = false
    @Environment(\.isFocused) private var focused
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        let plated = kind == .action || kind == .primary
        let transport = kind == .transport || kind == .play
        let accented = kind == .primary || kind == .play
        let outline = focused && kind != .navigation && kind != .row
        let shape = RoundedRectangle(cornerRadius: 10 * ScreenroomTheme.scale)
        let color = focused || selected || accented ? ScreenroomTheme.cream :
            kind == .navigation || kind == .link ? ScreenroomTheme.muted :
            kind == .row ? ScreenroomTheme.text : ScreenroomTheme.bright
        configuration.label
            .font(ScreenroomTheme.body.weight(accented ? .semibold : .medium))
            .padding(.horizontal, plated ? 16 : kind == .link || kind == .tab ? 10 : 0)
            .frame(minHeight: transport ? 0 : ScreenroomTheme.controlSize)
            .foregroundStyle(color)
            .contentShape(shape)
            .background {
                if focused || (selected && kind == .tab) {
                    DotField().clipShape(shape)
                } else {
                    shape.fill(configuration.isPressed ? ScreenroomTheme.hover :
                        kind == .primary ? ScreenroomTheme.hover : plated || kind == .tab ? ScreenroomTheme.raised : .clear)
                }
            }
            .overlay {
                shape.strokeBorder(outline ? ScreenroomTheme.cream.opacity(0.85) :
                    plated ? ScreenroomTheme.hairline : .clear,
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

struct DotMeter: View {
    let fraction: Double
    var seek = false
    var showThumb = true
    static func center(fraction: Double, width: CGFloat, pitch: CGFloat) -> CGFloat {
        let inset = min(width / 2, pitch * 1.82)
        return inset + (width - inset * 2) * min(1, max(0, CGFloat(fraction)))
    }
    var body: some View {
        Canvas { context, size in
            let pitch = 6 * ScreenroomTheme.scale
            let position = seek && showThumb ? Self.center(fraction: fraction, width: size.width, pitch: pitch)
                : size.width * min(1, max(0, CGFloat(fraction)))
            var on = Path(), off = Path()
            for x in stride(from: pitch / 2, to: size.width, by: pitch) {
                for y: CGFloat in [-0.5, 0.5] {
                    let r = pitch * 0.355
                    let dot = CGRect(x: x - r, y: size.height / 2 + pitch * y - r, width: 2 * r, height: 2 * r)
                    if fraction >= 1 || (fraction > 0 && x <= position) { on.addEllipse(in: dot) } else { off.addEllipse(in: dot) }
                }
            }
            context.fill(on, with: .color(seek ? ScreenroomTheme.cream : ScreenroomTheme.status))
            context.fill(off, with: .color(.white.opacity(0.32)))
            if seek && showThumb && size.width > pitch {
                let r = min(pitch * 1.32, (size.width - pitch) / 2)
                let tip = Path(ellipseIn: CGRect(x: position - r, y: size.height / 2 - r, width: 2 * r, height: 2 * r))
                context.stroke(tip, with: .color(.black), lineWidth: pitch)
                context.fill(tip, with: .color(ScreenroomTheme.error))
            }
        }.frame(height: 24 * ScreenroomTheme.scale).allowsHitTesting(false)
    }
}

struct DotActivity: View {
    var placeholder = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    var body: some View {
        let pitch = 7 * ScreenroomTheme.scale
        TimelineView(.animation(minimumInterval: 1 / 24, paused: reduceMotion)) { tick in
            Canvas { context, size in
                let progress = tick.date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: 1.4) / 1.4
                let x: CGFloat = reduceMotion ? 0.5 : CGFloat(progress * 1.8 - 0.4)
                let band = size.width * 0.32
                var dots = Path()
                for u in stride(from: pitch / 2, to: size.width, by: pitch) {
                    for v in stride(from: pitch / 2, to: size.height, by: pitch) {
                        let r = pitch * (placeholder ? 0.24 : 0.33)
                        dots.addEllipse(in: CGRect(x: u - r, y: v - r, width: 2 * r, height: 2 * r))
                    }
                }
                let dim = ScreenroomTheme.status.opacity(0.28)
                context.fill(dots, with: .linearGradient(Gradient(colors: [dim, ScreenroomTheme.status, dim]),
                    startPoint: CGPoint(x: x * size.width - band, y: 0),
                    endPoint: CGPoint(x: x * size.width + band, y: band * 0.35)))
            }
        }
        .frame(width: placeholder ? nil : 14 * pitch, height: placeholder ? nil : 2 * pitch)
        .allowsHitTesting(false)
    }
}

struct DotGlyph: View {
    let symbol: String
    let size: CGFloat
    private static let digits = [
        [14,17,19,21,25,17,14], [4,12,4,4,4,4,14], [14,17,1,2,4,8,31], [30,1,1,14,1,1,30],
        [2,6,10,18,31,2,2], [31,16,30,1,1,17,14], [6,8,16,30,17,17,14], [31,1,2,4,8,8,8],
        [14,17,17,14,17,17,14], [14,17,17,15,1,2,12]
    ]
    var body: some View {
        let clock = symbol.contains(":")
        let cells = symbol.reduce(-1) { $0 + ($1 == ":" ? 3 : 6) }
        Canvas { context, bounds in
            let warm = ScreenroomTheme.cream
            if symbol == "play.fill" {
                let scale = bounds.height / 104
                for i in 0..<5 {
                    for j in 0..<(5 - i) {
                        let x = CGFloat(28 + 20 * i)
                        let y = CGFloat(64 + 14 * (j - 2) + 7 * i)
                        let rect = CGRect(x: (x - 18.2) * scale, y: (y - 18.2) * scale,
                                          width: 12.4 * scale, height: 12.4 * scale)
                        context.fill(Path(ellipseIn: rect), with: .color(i == 4 ? ScreenroomTheme.error : warm))
                    }
                }
                return
            }
            let skip = symbol.hasSuffix(".10")
            let pitch = bounds.height / (clock ? 7 : skip ? 19 : 17)
            var path = Path()
            func dot(_ x: Int, _ y: Int) {
                let r = pitch * (skip ? 0.45 : 0.405)
                path.addEllipse(in: CGRect(x: (CGFloat(x) + 0.5) * pitch - r,
                    y: (CGFloat(y) + 0.5) * pitch - r, width: 2 * r, height: 2 * r))
            }
            func line(_ x: Int, _ y: Int, _ u: Int, _ v: Int) {
                let steps = max(1, abs(u - x), abs(v - y))
                for i in 0...steps { dot(x + i * (u - x) / steps, y + i * (v - y) / steps) }
            }
            func box(_ x: Int, _ y: Int, _ w: Int, _ h: Int) {
                line(x,y,x+w,y); line(x,y,x,y+h); line(x+w,y,x+w,y+h); line(x,y+h,x+w,y+h)
            }
            func digits(_ string: String, at start: Int, y: Int) {
                var n = start
                for c in string {
                    if let value = c.wholeNumberValue, value < 10 {
                        for (row, bits) in Self.digits[value].enumerated() {
                            for x in 0..<5 where bits & (16 >> x) != 0 { dot(n + x, y + row) }
                        }
                        n += 6
                    } else { dot(n, y + 2); dot(n, y + 5); n += 3 }
                }
            }
            switch symbol {
            case "gobackward.10", "goforward.10":
                let f = symbol == "goforward.10" ? -1 : 1
                for i in 0...34 {
                    let a = -1.57 + Double(i) * 0.135
                    dot(9 + f * Int((8 * cos(a)).rounded()), 10 + Int((8 * sin(a)).rounded()))
                }
                for i in 1...2 { dot(9 + f * i, 2 - i); dot(9 + f * i, 2 + i) }
                digits("10", at: 4, y: 7)
            case "pause.fill":
                for x in [3,4,5,11,12,13] { line(x,2,x,14) }
            case "chevron.left": line(1,8,15,8); line(1,8,7,2); line(1,8,7,14)
            case "magnifyingglass":
                for i in 0..<32 {
                    let a = Double(i) * .pi / 16
                    dot(6 + Int((5 * cos(a)).rounded()), 6 + Int((5 * sin(a)).rounded()))
                }
                line(10,10,15,15)
            case "captions.bubble": box(0,2,16,12); line(3,8,6,8); line(9,8,13,8); line(4,11,12,11)
            case "speaker.slash", "speaker.wave.2", "speaker.wave.2.circle", "waveform":
                for x in 1...8 { let n = max(2, x - 2); line(x,8-n,x,8+n) }
                if symbol == "speaker.slash" { line(11,6,15,10); line(11,10,15,6) }
                else {
                    for x in [11,14] {
                        let n = x - 9
                        for y in (-n)...n { dot(x + 1 - y*y/(x-6), 8+y) }
                    }
                }
            case "gearshape":
                for i in [3,8,13] {
                    let x = i == 8 ? 11 : 5
                    line(1,i,x-3,i); line(x+3,i,15,i); box(x-1,i-1,2,2)
                }
            case "arrow.up.left.and.arrow.down.right", "arrow.down.right.and.arrow.up.left":
                let inward = symbol.hasPrefix("arrow.down")
                for x in [1,15] {
                    for y in [2,14] {
                        let u = x + (x < 8 ? 5 : -5), v = y + (y < 8 ? 5 : -5)
                        line(x,inward ? v : y,u,inward ? v : y); line(inward ? u : x,y,inward ? u : x,v)
                    }
                }
            case "minus", "plus": line(2,8,14,8); if symbol == "plus" { line(8,2,8,14) }
            case "stop.fill": for x in 3...13 { line(x,3,x,13) }
            case "error", "xmark": line(2,2,14,14); line(2,14,14,2)
            default: digits(symbol, at: 0, y: 0)
            }
            context.fill(path, with: .color(symbol == "error" ? ScreenroomTheme.error : warm))
        }
        .frame(width: clock ? CGFloat(cells) * size / 7 : size, height: size)
        .accessibilityHidden(true)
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
