import SwiftUI

private struct RailBounds: PreferenceKey {
    static let defaultValue = CGRect.zero
    static func reduce(value: inout CGRect, nextValue: () -> CGRect) { value = nextValue() }
}

struct CatalogRail<Content: View>: View {
    @ViewBuilder let content: () -> Content
    @Namespace private var space
    @State private var bounds = CGRect.zero

    var body: some View {
        ScrollView(.horizontal) {
            content()
                .background {
                    GeometryReader { proxy in
                        Color.clear.preference(key: RailBounds.self, value: proxy.frame(in: .named(space)))
                    }
                }
        }
        .coordinateSpace(name: space)
        .onPreferenceChange(RailBounds.self) { bounds = $0 }
        .scrollIndicators(.hidden)
        .overlay {
            GeometryReader { proxy in
                HStack {
                    if bounds.minX < -2 { cue("chevron.left") }
                    Spacer()
                    if bounds.maxX > proxy.size.width + 2 { cue("chevron.right") }
                }.frame(maxHeight: .infinity)
            }.allowsHitTesting(false).accessibilityHidden(true)
        }
    }

    private func cue(_ symbol: String) -> some View {
        Image(systemName: symbol).font(ScreenroomTheme.caption.bold())
            .foregroundStyle(ScreenroomTheme.cream).padding(8)
            .background(.black.opacity(0.85), in: Circle())
    }
}

struct CatalogSkeleton: View {
    enum Shape { case titles, wide, people, settings }
    var shape: Shape = .titles
    var compact = false
    var rows = 1

    private var width: CGFloat {
        switch shape {
        case .titles: compact ? 136 : ScreenroomTheme.posterWidth
        case .wide: compact ? 146 : ScreenroomTheme.wideWidth * 0.65
        case .people: compact ? 84 : 104 * ScreenroomTheme.scale
        case .settings: 0
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: ScreenroomTheme.gap) {
            ForEach(0..<rows, id: \.self) { _ in
                if shape == .settings {
                    block.frame(height: ScreenroomTheme.controlSize)
                } else {
                    let height = shape == .titles ? width * 1.5 : shape == .wide ? width * 9 / 16 : width
                    GeometryReader { proxy in
                        HStack(spacing: ScreenroomTheme.gap) {
                            ForEach(0...Int(max(0, proxy.size.width) / width), id: \.self) { _ in
                                VStack(alignment: .leading, spacing: 10) {
                                    block.frame(width: width, height: height)
                                        .clipShape(RoundedRectangle(cornerRadius: shape == .people ? width / 2 : ScreenroomTheme.radius))
                                    block.frame(width: width * 0.78, height: 14 * ScreenroomTheme.scale)
                                    block.frame(width: width * 0.5, height: 10 * ScreenroomTheme.scale)
                                }
                            }
                        }
                    }.frame(height: height + 20 + 24 * ScreenroomTheme.scale).clipped()
                }
            }
        }.accessibilityHidden(true).allowsHitTesting(false)
    }

    private var block: some View {
        RoundedRectangle(cornerRadius: ScreenroomTheme.controlRadius).fill(ScreenroomTheme.raised)
    }
}
