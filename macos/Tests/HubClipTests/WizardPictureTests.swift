import HubClipCore
import Testing
@testable import HubClip

@Test(arguments: [false, true])
func aTVThatAnswersIsSolidAndLitBeforeItsInputIsSaved(joined: Bool) {
    func scene(_ step: SetupStep) -> WizardPicture.Scene {
        let view = setupExample(step: step, joined: joined, tv: "Den TV", peer: "PC")
        #expect(!view.done.tv)
        return WizardPicture.Scene(view)
    }
    for step in [SetupStep.hdmi, .hdmiTry] {
        let shown = scene(step)
        #expect(shown.tv && shown.wired && shown.litTV && shown.badge)
    }
    // Which input it is on is not known here.
    let pick = scene(.hdmiPick)
    #expect(pick.tv && pick.wired && !pick.litTV && !pick.badge)
}
