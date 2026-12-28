import SwiftUI

/// How large HubClip may be, in points, for the part of a screen that the menu
/// bar and the Dock leave free. docs/DEVELOPING.md has the rule for every system.
enum Fit {
    static let gap: CGFloat = 12
    private static let edge: CGFloat = 8

    static func panel(in area: CGSize) -> CGSize {
        CGSize(width: between(360, area.width * 0.21, 400), height: min(between(400, area.height * 0.46, 560), area.height * 0.7)).rounded
    }

    /// Settings that need more scroll.
    static func settings(in area: CGSize) -> CGFloat { min(640, area.height * 0.7).rounded() }

    /// Where the panel goes to be seen next to another window: on its roomier
    /// side, level with its top. Y points up.
    static func beside(_ other: CGRect, _ size: CGSize, in area: CGRect) -> CGRect {
        let onRight = area.maxX - other.maxX >= other.minX - area.minX
        let x = onRight ? other.maxX + gap : other.minX - gap - size.width
        let top = min(other.maxY, area.maxY - edge)
        return CGRect(
            x: min(max(x, area.minX + edge), area.maxX - edge - size.width),
            y: max(top - size.height, area.minY + edge), width: size.width, height: size.height)
    }

    private static func between(_ low: CGFloat, _ value: CGFloat, _ high: CGFloat) -> CGFloat { min(max(value, low), high) }
}

private extension CGSize {
    var rounded: CGSize { CGSize(width: width.rounded(), height: height.rounded()) }
}

/// Its content's own height, up to a limit.
struct Capped: Layout {
    let width: CGFloat
    let limit: CGFloat

    func sizeThatFits(proposal _: ProposedViewSize, subviews: Subviews, cache _: inout ()) -> CGSize {
        let own = subviews.first?.sizeThatFits(ProposedViewSize(width: width, height: nil)).height ?? 0
        return CGSize(width: width, height: min(own, limit))
    }

    func placeSubviews(in bounds: CGRect, proposal _: ProposedViewSize, subviews: Subviews, cache _: inout ()) {
        subviews.first?.place(at: bounds.origin, proposal: ProposedViewSize(bounds.size))
    }
}

/// The height the settings may have on the screen they are on.
@MainActor @Observable
final class Room {
    var height = Fit.settings(in: CGSize(width: 1920, height: 986))
}
