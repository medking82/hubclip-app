using System;
using System.Collections.Generic;
using System.Linq;
using static HubClip.Words;

namespace HubClip
{
    /// Draws the same states the core would return, with made-up values for snapshots.
    static class SetupSamples
    {
        public sealed class Fixture
        {
            public string Name { get; }
            public SetupView View { get; }
            public string Address { get; }
            public string Typed { get; }
            public bool Login { get; }
            public bool ChoosesNothing { get; }

            /// With monitors, and with or without a TV.
            internal Fixture(string name, Step step, bool tv, ScreenInfo[] monitors, Action<SetupView> change = null, bool nothing = false)
            {
                Name = name;
                View = Core.Example(step, tv ? T("Living Room TV", "客厅电视") : null, monitors, "Mac");
                View.Side = SetupSide.Here;
                change?.Invoke(View);
                Address = Typed = "";
                Login = true;
                ChoosesNothing = nothing;
            }

            internal Fixture(string name, Step step, Action<SetupView> change = null,
                bool joined = false, bool nothing = false, string address = "", string typed = "", bool login = true)
            {
                Name = name;
                View = Core.Example(step, joined, T("Living Room TV", "客厅电视"), "Mac");
                View.Side = joined ? (SetupSide?)null : SetupSide.Here;
                change?.Invoke(View);
                ChoosesNothing = nothing;
                Address = address;
                Typed = typed;
                Login = login;
            }
        }

        static Fixture ForStep(Step step) => step switch
        {
            Step.Welcome => new Fixture("welcome", Step.Welcome),
            Step.TvSearch => new Fixture("tvSearch", Step.TvSearch),
            Step.TvFound => new Fixture("tvFound", Step.TvFound),
            Step.TvAllow => new Fixture("tvAllow", Step.TvAllow),
            Step.TvNone => new Fixture("tvNone", Step.TvNone),
            Step.Hdmi => new Fixture("hdmi", Step.Hdmi),
            Step.HdmiPick => new Fixture("hdmiPick", Step.HdmiPick),
            Step.HdmiTry => new Fixture("hdmiTry", Step.HdmiTry),
            Step.MonitorAllow => null, // Only Ubuntu asks for permission.
            Step.MonitorInput => new Fixture("monitorInput", Step.MonitorInput, true, Monitors(1)),
            Step.MonitorPick => new Fixture("monitorPick", Step.MonitorPick, true, Monitors(1)),
            Step.MonitorSilent => new Fixture("monitorSilent", Step.MonitorSilent, true, Monitors(1)),
            Step.Learn => new Fixture("learn", Step.Learn),
            Step.Learned => new Fixture("learned", Step.Learned),
            Step.LearnNone => new Fixture("learnNone", Step.LearnNone),
            Step.LearnTrace => new Fixture("learnTrace", Step.LearnTrace),
            Step.Code => new Fixture("code", Step.Code),
            Step.Join => new Fixture("join", Step.Join, typed: "48291"),
            Step.Check => new Fixture("check", Step.Check),
        };

        public static IReadOnlyList<Fixture> Fixtures() =>
            Enum.GetValues(typeof(Step)).Cast<Step>().Select(ForStep).Where(fixture => fixture != null).Concat(new[]
        {
            new Fixture("learnSettling", Step.Learn, v =>
            {
                v.Presses = 1;
                v.Side = SetupSide.Away;
                v.Settling = true;
            }),
            new Fixture("learnTwo", Step.Learn, v => v.Presses = 2),
            new Fixture("checkSkipped", Step.Check, v =>
            {
                v.Done.Hub = false;
                v.Done.Peer = false;
                v.Peer = null;
            }),
            new Fixture("checkReplug", Step.Check, v => v.Replug = true, login: false),
            new Fixture("checkClipboardOnly", Step.Check, v =>
            {
                v.Done = default;
                v.Tv = null;
                v.Input = null;
                v.Peer = null;
                v.Screens = Array.Empty<ScreenInfo>();
            }),
            new Fixture("checkJoined", Step.Check, v =>
            {
                v.Joined = true;
                v.Input = v.Screens[0].Input = 2;
            }),
            new Fixture("joinWrong", Step.Join, v =>
            {
                v.Trouble = Trouble.WrongDigits;
                v.TriesLeft = 2;
            }, typed: "482919"),
            new Fixture("joining", Step.Join, v => v.Joining = true, typed: "482916"),
            new Fixture("tvNoneAddress", Step.TvNone, address: "192.0.2.10"),
            new Fixture("notAllowed", Step.TvFound, v => v.Trouble = Trouble.NotAllowed),
            new Fixture("digitsOver", Step.Code, v =>
            {
                v.Digits = null;
                v.Trouble = Trouble.DigitsOver;
            }),
            new Fixture("joinedAllow", Step.TvAllow, joined: true),
            new Fixture("joinedHdmi", Step.Hdmi, joined: true),
            new Fixture("joinedPick", Step.HdmiPick, joined: true),
            new Fixture("joinedTry", Step.HdmiTry, joined: true),
            new Fixture("tvFoundLong", Step.TvFound, LongTv),
            new Fixture("checkLong", Step.Check, v =>
            {
                LongTv(v);
                v.Screens[0].Name = v.Tv;
                v.Peer = T("An Extremely Long Name for the Other Computer on the Desk", "摆在书桌上的另一台名字长到需要在电脑轮廓内收起的电脑");
            }),
            new Fixture("foundTvAndMonitor", Step.TvFound, true, Monitors(1)),
            new Fixture("foundOnlyMonitor", Step.TvFound, false, Monitors(1)),
            new Fixture("foundTwoTvsAndMonitor", Step.TvFound, true, Monitors(1),
                v => v.Tvs = new[] { v.Tvs[0], T("Guest Room TV", "客房电视") }),
            new Fixture("foundNothingChosen", Step.TvFound, true, Monitors(1), nothing: true),
            new Fixture("monitorPickThree", Step.MonitorPick, true, Monitors(1), v => v.MonitorInputs = v.MonitorInputs.Take(3).ToArray()),
            new Fixture("monitorPickBusy", Step.MonitorPick, true, Monitors(1), v =>
            {
                v.MonitorInputs = Array.Empty<int>();
                v.MonitorBusy = true;
            }),
            new Fixture("monitorSilentAlike", Step.MonitorSilent, true, Monitors(1), v => v.Trouble = Trouble.MonitorsAlike),
            new Fixture("checkTwoScreens", Step.Check, true, Monitors(1)),
            new Fixture("checkOnlyMonitor", Step.Check, false, Monitors(1)),
            new Fixture("checkThreeScreens", Step.Check, true, Monitors(2)),
        }).ToArray();

        public static ScreenInfo[] Monitors(int count) => new[]
        {
            Monitor("Dell U2723QE", 1, 0x0f), Monitor(T("Desk Monitor", "书桌显示器"), 2, 0x1b),
        }.Take(count).ToArray();

        static ScreenInfo Monitor(string name, int model, int input) => new ScreenInfo
        {
            Id = new Dictionary<string, object> { ["Monitor"] = new Dictionary<string, object>
            {
                ["maker"] = "XYZ", ["model"] = model, ["serial"] = 0, ["serial_text"] = null, ["name"] = name,
            } },
            Name = name, Input = input,
        };

        static void LongTv(SetupView view)
        {
            view.Tv = T("A Very Long Living Room Television Name for Checking Truncation", "客厅里用来检查过长名字是否会在电视轮廓内收起的电视");
            view.Tvs = new[] { view.Tv };
        }
    }
}
