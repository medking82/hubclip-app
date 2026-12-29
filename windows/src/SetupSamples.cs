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

            internal Fixture(string name, Step step, Action<SetupView> change = null,
                bool joined = false, string address = "", string typed = "", bool login = true)
            {
                Name = name;
                View = Core.Example(step, joined, T("Living Room TV", "客厅电视"), "Mac");
                View.Side = joined ? (SetupSide?)null : SetupSide.Here;
                change?.Invoke(View);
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
            Step.Learn => new Fixture("learn", Step.Learn),
            Step.Learned => new Fixture("learned", Step.Learned),
            Step.LearnNone => new Fixture("learnNone", Step.LearnNone),
            Step.LearnTrace => new Fixture("learnTrace", Step.LearnTrace),
            Step.Code => new Fixture("code", Step.Code),
            Step.Join => new Fixture("join", Step.Join, typed: "48291"),
            Step.Check => new Fixture("check", Step.Check),
        };

        public static IReadOnlyList<Fixture> Fixtures() =>
            Enum.GetValues(typeof(Step)).Cast<Step>().Select(ForStep).Concat(new[]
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
            }),
            new Fixture("checkJoined", Step.Check, v =>
            {
                v.Joined = true;
                v.Input = 2;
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
                v.Peer = T("An Extremely Long Name for the Other Computer on the Desk", "摆在书桌上的另一台名字长到需要在电脑轮廓内收起的电脑");
            }),
        }).ToArray();

        static void LongTv(SetupView view)
        {
            view.Tv = T("A Very Long Living Room Television Name for Checking Truncation", "客厅里用来检查过长名字是否会在电视轮廓内收起的电视");
            view.Tvs = new[] { view.Tv };
        }
    }
}
