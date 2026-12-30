#if DEBUG
    import HubClipCore
    import SwiftUI

    @MainActor
    enum WizardSamples {
        struct Fixture {
            let name: String
            var view: SetupView
            var address = ""
            var typed = ""
            var login = true
            var paste = false
            var choosesNothing = false

            init(_ name: String, _ step: SetupStep, joined: Bool = false, words: WizardWords) {
                self.name = name
                let tv = words.language.hasPrefix("zh") ? "客厅电视" : "Living Room TV"
                var view = setupExample(step: step, joined: joined, tv: tv, peer: "PC")
                view.side = joined ? nil : .here
                self.view = view
                if step == .join { typed = "48291" }
            }

            @MainActor func drawing(words: WizardWords) -> some View {
                let model = SetupModel(view: view) { [view] _ in view }
                let controls = WizardControls(model: model, words: words, sample: true,
                                              address: address, digits: typed, pasteAllowed: paste, login: login)
                if choosesNothing { controls.chooseNothing() }
                return WizardView(controls: controls).frame(width: 520, height: 680)
                    .environment(\.locale, Locale(identifier: words.language))
            }
        }

        static func monitors(_ words: WizardWords) -> [Screen] {
            [("Dell U2723QE", 1, 0x0F), (words.language.hasPrefix("zh") ? "书桌显示器" : "Desk Monitor", 2, 0x1B)].map { name, model, input in
                Screen(id: .monitor(maker: "XYZ", model: model, serial: 0, serialText: nil, name: name),
                       name: name, input: input, enabled: true)
            }
        }

        static func screens(_ words: WizardWords) -> [Screen] {
            [Screen(id: .tv, name: words.language.hasPrefix("zh") ? "客厅电视" : "Living Room TV", input: 1, enabled: true),
             monitors(words)[0]]
        }

        static func fixtures(words: WizardWords) -> [Fixture] {
            let base: [(String, SetupStep)] = [
                ("welcome", .welcome), ("tvSearch", .tvSearch), ("tvFound", .tvFound), ("tvAllow", .tvAllow),
                ("tvNone", .tvNone), ("hdmi", .hdmi), ("hdmiPick", .hdmiPick), ("hdmiTry", .hdmiTry),
                ("learn", .learn), ("learned", .learned), ("learnNone", .learnNone), ("learnTrace", .learnTrace),
                ("code", .code), ("join", .join), ("check", .check),
            ]
            func fixture(_ name: String, _ step: SetupStep, _ update: (inout Fixture) -> Void) -> Fixture {
                var item = Fixture(name, step, words: words)
                update(&item)
                return item
            }
            var all = base.map { Fixture($0.0, $0.1, words: words) }
            all += [
                fixture("learnSettling", .learn) {
                    $0.view.presses = 1
                    $0.view.side = .away
                    $0.view.settling = true
                },
                fixture("learnTwo", .learn) { $0.view.presses = 2 },
                fixture("checkSkipped", .check) {
                    $0.view.done.hub = false
                    $0.view.done.peer = false
                    $0.view.peer = nil
                },
                fixture("checkReplug", .check) {
                    $0.view.replug = true
                    $0.login = false
                },
                fixture("checkClipboardOnly", .check) {
                    $0.view.done = SetupView.welcome.done
                    $0.view.tv = nil
                    $0.view.input = nil
                    $0.view.peer = nil
                    $0.view.screens = []
                },
                fixture("checkJoined", .check) {
                    $0.view.joined = true
                    $0.view.input = 2
                    $0.view.screens[0].input = 2
                },
                fixture("joinWrong", .join) {
                    $0.typed = "482919"
                    $0.view.trouble = .wrongDigits(triesLeft: 2)
                },
                fixture("joining", .join) {
                    $0.typed = "482916"
                    $0.view.joining = true
                },
                fixture("tvNoneAddress", .tvNone) { $0.address = "192.0.2.10" },
                fixture("notAllowed", .tvFound) { $0.view.trouble = .notAllowed },
                fixture("digitsOver", .code) {
                    $0.view.digits = nil
                    $0.view.trouble = .digitsOver
                },
                fixture("checkPasteAllowed", .check) { $0.paste = true },
            ]
            for (name, step) in [("joinedAllow", SetupStep.tvAllow), ("joinedHdmi", .hdmi), ("joinedPick", .hdmiPick), ("joinedTry", .hdmiTry)] {
                all.append(Fixture(name, step, joined: true, words: words))
            }
            for (name, step) in [("tvFoundLong", SetupStep.tvFound), ("checkLong", .check)] {
                all.append(fixture(name, step) {
                    let tv = words.language.hasPrefix("zh") ? "客厅里用来检查过长名字是否会在电视轮廓内收起的电视" : "A Very Long Living Room Television Name for Checking Truncation"
                    $0.view.tv = tv
                    $0.view.tvs = [tv]
                    if step == .check {
                        $0.view.screens[0].name = tv
                        $0.view.peer = words.language.hasPrefix("zh") ? "摆在书桌上的另一台名字长到需要在电脑轮廓内收起的电脑" : "An Extremely Long Name for the Other Computer on the Desk"
                    }
                })
            }
            let tv = words.language.hasPrefix("zh") ? "客厅电视" : "Living Room TV"
            let two = monitors(words)
            let one = [two[0]]
            func with(_ name: String, _ step: SetupStep, tv: String?, _ monitors: [Screen], _ update: (inout Fixture) -> Void = { _ in }) {
                all.append(fixture(name, step) {
                    $0.view = setupExampleWithMonitors(step: step, tv: tv, monitors: monitors, peer: "PC")
                    $0.view.side = .here
                    update(&$0)
                })
            }
            with("foundTvAndMonitor", .tvFound, tv: tv, one)
            with("foundOnlyMonitor", .tvFound, tv: nil, one)
            with("foundTwoTvsAndMonitor", .tvFound, tv: tv, one) {
                $0.view.tvs.append(words.language.hasPrefix("zh") ? "客房电视" : "Guest Room TV")
            }
            with("foundNothingChosen", .tvFound, tv: tv, one) { $0.choosesNothing = true }
            with("monitorInput", .monitorInput, tv: tv, one)
            with("monitorPick", .monitorPick, tv: tv, one)
            with("monitorPickThree", .monitorPick, tv: tv, one) { $0.view.monitorInputs.removeLast() }
            with("monitorPickBusy", .monitorPick, tv: tv, one) {
                $0.view.monitorInputs = []
                $0.view.monitorBusy = true
            }
            with("monitorSilent", .monitorSilent, tv: tv, one)
            with("monitorSilentAlike", .monitorSilent, tv: tv, one) { $0.view.trouble = .monitorsAlike }
            with("checkTwoScreens", .check, tv: tv, one)
            with("checkOnlyMonitor", .check, tv: nil, one)
            with("checkThreeScreens", .check, tv: tv, two)
            return all
        }
    }
#endif
