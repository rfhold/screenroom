import SwiftUI

enum ScreenroomTheme {
    static let content = Color(red: 0.063, green: 0.067, blue: 0.075)
    static let sidebar = Color(red: 0.094, green: 0.098, blue: 0.114)
    static let surface = Color(red: 0.133, green: 0.141, blue: 0.165)
    static let accent = Color(red: 1, green: 0.475, blue: 0.357)
    static let cream = Color(red: 1, green: 0.96, blue: 0.875)
    static let muted = Color(red: 0.71, green: 0.72, blue: 0.76)

    static func tint(for id: String) -> Color {
        let palette = [
            Color(red: 0.33, green: 0.58, blue: 0.69),
            Color(red: 0.72, green: 0.42, blue: 0.33),
            Color(red: 0.58, green: 0.44, blue: 0.70),
            Color(red: 0.40, green: 0.61, blue: 0.52),
            Color(red: 0.68, green: 0.48, blue: 0.35),
            Color(red: 0.40, green: 0.48, blue: 0.76),
            Color(red: 0.68, green: 0.36, blue: 0.48)
        ]
        let hash = id.utf16.reduce(UInt32(0)) { ($0 &* 31) &+ UInt32($1) }
        return palette[Int(hash) % palette.count]
    }
    #if os(tvOS)
    static let posterWidth: CGFloat = 220
    static let wideWidth: CGFloat = 420
    static let inset: CGFloat = 40
    static let controlSize: CGFloat = 60
    static let detailPosterWidth: CGFloat = 240
    static let detailMaxWidth: CGFloat = 1600
    static let personWidth: CGFloat = 180
    #else
    static let posterWidth: CGFloat = 160
    static let wideWidth: CGFloat = 304
    static let inset: CGFloat = 24
    static let controlSize: CGFloat = 44
    static let detailPosterWidth: CGFloat = 200
    static let detailMaxWidth: CGFloat = 1120
    static let personWidth: CGFloat = 140
    #endif
}
