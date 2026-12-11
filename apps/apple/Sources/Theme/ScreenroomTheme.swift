import SwiftUI

enum ScreenroomTheme {
    static let content = Color(white: 0.06)
    static let sidebar = Color(white: 0.09)
    #if os(tvOS)
    static let posterWidth: CGFloat = 220
    static let inset: CGFloat = 40
    static let controlSize: CGFloat = 60
    static let detailPosterWidth: CGFloat = 240
    static let detailMaxWidth: CGFloat = 1600
    static let personWidth: CGFloat = 180
    #else
    static let posterWidth: CGFloat = 160
    static let inset: CGFloat = 24
    static let controlSize: CGFloat = 44
    static let detailPosterWidth: CGFloat = 200
    static let detailMaxWidth: CGFloat = 1120
    static let personWidth: CGFloat = 140
    #endif
}
