import SwiftUI

/// A short line near the top of the screen that takes neither clicks nor keys.
@MainActor
enum Notice {
    private static var window: NSPanel?

    static func show(_ text: LocalizedStringKey) {
        window?.orderOut(nil)
        let view = NSHostingView(rootView: Text(text)
            .font(.system(size: 14, weight: .medium))
            .padding(.horizontal, 18).padding(.vertical, 10)
            .background(.regularMaterial, in: .capsule)
            .overlay { Capsule().strokeBorder(.primary.opacity(0.12)) }
            .padding(12))
        let size = view.fittingSize
        let area = NSScreen.main?.visibleFrame ?? .zero
        let frame = NSRect(x: area.midX - size.width / 2, y: area.maxY - size.height, width: size.width, height: size.height)
        let panel = NSPanel(contentRect: frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        panel.level = .popUpMenu
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = false
        panel.ignoresMouseEvents = true
        panel.isReleasedWhenClosed = false
        panel.contentView = view
        panel.orderFrontRegardless()
        window = panel
        Task {
            try? await Task.sleep(for: .seconds(2))
            panel.orderOut(nil)
            if window === panel { window = nil }
        }
    }
}
