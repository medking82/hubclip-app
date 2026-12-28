#if DEBUG
    import HubClipCore
    import SwiftUI

    /// `HubClip --snapshot folder` draws the interface with sample content.
    @MainActor
    enum Snapshot {
        static func runIfAsked(hub: HubModel) -> Bool {
            let arguments = CommandLine.arguments
            guard let i = arguments.firstIndex(of: "--snapshot"), i + 1 < arguments.count else { return false }
            let folder = URL(filePath: arguments[i + 1])
            let now = UInt64(Date.now.timeIntervalSince1970 * 1000)
            let sample = folder.appending(path: "sample.png").path(percentEncoded: false)
            let chinese = Locale.preferredLanguages.first?.hasPrefix("zh") == true
            func words(_ english: String, _ other: String) -> ClipContent {
                .text(text: chinese ? other : english)
            }
            let contents: [(ClipContent, String, UInt64)] = [
                (words("The meeting moved to Thursday at 3 pm, same room.", "会议改到周四下午 3 点，地点不变。"), thisMac, 5),
                (.image(path: sample, width: 1760, height: 1240), "PC", 120),
                (.text(text: "cargo test --workspace"), "PC", 360),
                (.text(text: "https://www.rust-lang.org/learn"), thisMac, 1080),
                (words("Bread, olive oil, two lemons, coffee beans", "面包、橄榄油、两个柠檬、咖啡豆"), "PC", 2460),
            ]
            let clips = ClipModel(clips: contents.enumerated().map {
                Clip(id: "\($0)", content: $1.0, source: $1.1, copied: now - $1.2 * 1000, pinned: $0 == 2)
            })
            let state = PanelState()
            state.shown = true
            state.focus = "1"
            Task {
                for (look, name) in [(NSAppearance.Name.aqua, "light"), (.darkAqua, "dark")] {
                    state.picked = []
                    await draw(PanelView(hub: hub, clips: clips, state: state).padding(24), "panel-\(name)", look, folder)
                    state.picked = ["0", "2"]
                    await draw(PanelView(hub: hub, clips: clips, state: state).padding(24), "picked-\(name)", look, folder)
                    await draw(SettingsView(hub: hub, clips: clips, updates: .sample), "settings-\(name)", look, folder)
                }
                NSApp.terminate(nil)
            }
            return true
        }

        private static func draw(_ view: some View, _ name: String, _ look: NSAppearance.Name, _ folder: URL) async {
            let host = NSHostingView(rootView: view)
            let window = NSWindow(contentRect: NSRect(origin: .zero, size: host.fittingSize), styleMask: .borderless, backing: .buffered, defer: false)
            window.appearance = NSAppearance(named: look)
            window.contentView = host
            window.orderBack(nil)
            try? await Task.sleep(for: .seconds(1))
            guard let bitmap = host.bitmapImageRepForCachingDisplay(in: host.bounds) else { return }
            host.cacheDisplay(in: host.bounds, to: bitmap)
            try? bitmap.representation(using: .png, properties: [:])?.write(to: folder.appending(path: "\(name).png"))
            window.orderOut(nil)
        }
    }
#endif
