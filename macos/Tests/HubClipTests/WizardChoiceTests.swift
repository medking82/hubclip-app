import HubClipCore
import Testing
@testable import HubClip

private func screen(_ name: String, model: UInt16) -> Screen {
    Screen(id: .monitor(maker: "XYZ", model: model, serial: 0, serialText: nil, name: name), name: name, input: 0x0F, enabled: true)
}

@MainActor
private func controls(_ step: SetupStep, tvs: [String], monitors: Int, change: (inout SetupView) -> Void = { _ in }) -> WizardControls {
    var view = setupExampleWithMonitors(step: step, tv: tvs.first, monitors: (0..<monitors).map { screen("Screen \($0)", model: UInt16($0)) }, peer: "PC")
    view.tvs = tvs
    change(&view)
    let model = SetupModel(view: view) { [view] _ in view }
    return WizardControls(model: model)
}

@MainActor @Test
func everythingFoundIsChosenButOnlyOneTV() {
    let both = controls(.tvFound, tvs: ["Den", "Guest"], monitors: 2)
    #expect(both.primary?.1 == .useScreens(tv: 0, monitors: [0, 1]))
    #expect(both.enabled(.main))
    both.activate(.tv(1))
    both.activate(.monitor(0))
    #expect(both.primary?.1 == .useScreens(tv: 1, monitors: [1]))
    #expect(both.chosenScreens.map(\.name) == ["Guest", "Screen 1"])
    both.activate(.tv(1))
    both.activate(.monitor(1))
    #expect(!both.enabled(.main))
    #expect(controls(.tvFound, tvs: ["Den"], monitors: 0).primary?.1 == .useTv(0))
}

@MainActor @Test
func theInputTheMonitorShowsIsChosenOnceTheListArrives() {
    let waiting = controls(.monitorPick, tvs: [], monitors: 1) {
        $0.monitorInputs = []
        $0.monitorBusy = true
    }
    #expect(!waiting.enabled(.main))
    let listed = controls(.monitorPick, tvs: [], monitors: 1) {
        $0.monitorInputs = [0x11, 0x0F]
        $0.monitorInput = 0x0F
    }
    #expect(listed.selectedPort == 0x0F && listed.enabled(.main))
    listed.activate(.port(0x11))
    #expect(listed.primary?.1 == .useMonitorInput(0x11))
}

@Test
func oneMonitorOrTwoScreensAreDrawnAsSuch() {
    let one = setupExampleWithMonitors(step: .check, tv: nil, monitors: [screen("Screen", model: 1)], peer: "PC")
    #expect(WizardPicture.Scene(one).monitor && !WizardPicture.Scene(one).split && !WizardPicture.Scene(one).badge)
    let two = setupExampleWithMonitors(step: .check, tv: "Den", monitors: [screen("Screen", model: 1)], peer: "PC")
    #expect(WizardPicture.Scene(two).split && WizardPicture.Scene(two).peerCable)
    let silent = setupExampleWithMonitors(step: .monitorSilent, tv: "Den", monitors: [screen("Screen", model: 1)], peer: "PC")
    #expect(!WizardPicture.Scene(silent).wired && !WizardPicture.Scene(silent).peerCable)
}
