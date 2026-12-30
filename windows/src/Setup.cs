using System;
using System.Collections.Generic;
using System.Linq;
using System.Web.Script.Serialization;

namespace HubClip
{
    enum Step
    {
        Welcome, TvSearch, TvFound, TvAllow, TvNone, Hdmi, HdmiPick, HdmiTry,
        MonitorAllow, MonitorInput, MonitorPick, MonitorSilent,
        Learn, Learned, LearnNone, LearnTrace, Code, Join, Check,
    }

    enum Item { Tv, Input, Hub, Peer, Screens }

    enum Trouble
    {
        None, NotAllowed, TvUnreachable, WrongDigits, DigitsOver, NoPeer, CouldNotSave, Other,
        MonitorsAlike,
    }

    enum SetupSide { Here, Away, Absent }

    struct SetupDone
    {
        public bool Tv, Input, Hub, Peer;
    }

    /// A TV or monitor that is set up.
    sealed class ScreenInfo
    {
        /// As the core wrote it, to send back.
        public object Id = "Tv";
        public string Name = "";
        public int Input = 1;
        public bool Enabled = true;

        public bool IsTv => Id is string;
        public string Key => IsTv ? (string)Id : new JavaScriptSerializer().Serialize(Id);

        public bool Same(ScreenInfo other) =>
            Key == other.Key && Name == other.Name && Input == other.Input && Enabled == other.Enabled;

        public static ScreenInfo[] ReadAll(object list) => ((object[])list).Cast<Dictionary<string, object>>().Select(s => new ScreenInfo
        {
            Id = s["screen"],
            Name = (string)s["name"],
            Input = Convert.ToInt32(s["input"]),
            Enabled = (bool)s["enabled"],
        }).ToArray();
    }

    /// What one answer from the core says to draw.
    sealed class SetupView
    {
        public Step Step;
        public bool Joined;
        public string[] Tvs = Array.Empty<string>();
        public string Tv;
        public int? Input;
        public ulong SecondsLeft;
        public int Presses;
        public bool Settling;
        public SetupSide? Side;
        public string Digits;
        public bool Joining;
        public string Peer;
        public SetupDone Done;
        public bool Replug;
        public Trouble Trouble;
        public int? TriesLeft;
        /// Names to choose from, the monitor being asked, and what it answered.
        public string[] Monitors = Array.Empty<string>();
        public string Monitor;
        public int? MonitorInput;
        public int[] MonitorInputs = Array.Empty<int>();
        public bool MonitorBusy;
        public ScreenInfo[] Screens = Array.Empty<ScreenInfo>();

        public bool DigitsOver => Step switch
        {
            Step.Code when Digits == null => Trouble switch
            {
                Trouble.DigitsOver => true,
                Trouble.None or Trouble.NotAllowed or Trouble.TvUnreachable or Trouble.WrongDigits
                    or Trouble.NoPeer or Trouble.CouldNotSave or Trouble.Other or Trouble.MonitorsAlike => false,
            },
            Step.Welcome or Step.TvSearch or Step.TvFound or Step.TvAllow or Step.TvNone or Step.Hdmi or Step.HdmiPick
                or Step.HdmiTry or Step.MonitorAllow or Step.MonitorInput or Step.MonitorPick or Step.MonitorSilent or Step.Learn or Step.Learned or Step.LearnNone or Step.LearnTrace or Step.Code or Step.Join or Step.Check => false,
        };

        public string HdmiName => Input.HasValue ? "HDMI " + Input.Value : "?";
        public bool AsksMonitor => Step == Step.MonitorAllow || Step == Step.MonitorInput || Step == Step.MonitorPick || Step == Step.MonitorSilent;
        /// Screens, the hub's button and the other computer.
        public bool[] Checked => new[] { Screens.Length > 0, Done.Hub, Done.Peer };
        public int Missing => Checked.Count(done => !done);

        public SetupView Clone()
        {
            var copy = (SetupView)MemberwiseClone();
            copy.Tvs = (string[])Tvs.Clone();
            copy.Screens = (ScreenInfo[])Screens.Clone();
            return copy;
        }

        public bool Same(SetupView other) => other != null
            && Step == other.Step && Joined == other.Joined && Tvs.SequenceEqual(other.Tvs)
            && Tv == other.Tv && Input == other.Input && SecondsLeft == other.SecondsLeft
            && Presses == other.Presses && Settling == other.Settling && Side == other.Side
            && Digits == other.Digits && Joining == other.Joining && Peer == other.Peer
            && Done.Tv == other.Done.Tv && Done.Input == other.Done.Input
            && Done.Hub == other.Done.Hub && Done.Peer == other.Done.Peer
            && Replug == other.Replug && Trouble == other.Trouble && TriesLeft == other.TriesLeft
            && Monitors.SequenceEqual(other.Monitors) && Monitor == other.Monitor && MonitorInput == other.MonitorInput
            && MonitorInputs.SequenceEqual(other.MonitorInputs) && MonitorBusy == other.MonitorBusy
            && Screens.Length == other.Screens.Length && Screens.Zip(other.Screens, (a, b) => a.Same(b)).All(same => same);

        public override string ToString() => Step.ToString();

        public static SetupView Read(Dictionary<string, object> s)
        {
            var done = (Dictionary<string, object>)s["done"];
            var side = (string)s["side"];
            var input = s["input"];
            var trouble = s["trouble"];
            var detail = trouble as Dictionary<string, object>;
            var name = detail == null ? (string)trouble : detail.Keys.Single();
            return new SetupView
            {
                Step = ReadName<Step>((string)s["step"]),
                Joined = (bool)s["joined"],
                Tvs = ((object[])s["tvs"]).Cast<string>().ToArray(),
                Tv = (string)s["tv"],
                Input = input == null ? (int?)null : Convert.ToInt32(input),
                SecondsLeft = Convert.ToUInt64(s["seconds_left"]),
                Presses = Convert.ToInt32(s["presses"]),
                Settling = (bool)s["settling"],
                Side = side == null ? (SetupSide?)null : ReadName<SetupSide>(side),
                Digits = (string)s["digits"],
                Joining = (bool)s["joining"],
                Peer = (string)s["peer"],
                Done = new SetupDone
                {
                    Tv = (bool)done["tv"],
                    Input = (bool)done["input"],
                    Hub = (bool)done["hub"],
                    Peer = (bool)done["peer"],
                },
                Replug = (bool)s["replug"],
                Trouble = name == null ? Trouble.None : ReadName<Trouble>(name),
                TriesLeft = detail == null ? (int?)null
                    : Convert.ToInt32(((Dictionary<string, object>)detail[name])["tries_left"]),
                Monitors = ((object[])s["monitors"]).Cast<string>().ToArray(),
                Monitor = (string)s["monitor"],
                MonitorInput = s["monitor_input"] == null ? (int?)null : Convert.ToInt32(s["monitor_input"]),
                MonitorInputs = ((object[])s["monitor_inputs"]).Select(Convert.ToInt32).ToArray(),
                MonitorBusy = (bool)s["monitor_busy"],
                Screens = ScreenInfo.ReadAll(s["screens"]),
            };
        }

        static T ReadName<T>(string name) where T : struct, Enum
        {
            if (name != null && Enum.IsDefined(typeof(T), name)) return (T)Enum.Parse(typeof(T), name);
            throw new FormatException("Unknown wizard " + typeof(T).Name);
        }
    }

    /// The asks as Rust's JSON reads them. Only some carry a value.
    static class Asks
    {
        public const string Look = nameof(Look), FindTv = nameof(FindTv), GoJoin = nameof(GoJoin),
            NotThisTv = nameof(NotThisTv), ConfirmInput = nameof(ConfirmInput), PickInput = nameof(PickInput),
            SawIt = nameof(SawIt), Learn = nameof(Learn), AcceptReplug = nameof(AcceptReplug),
            ShowDigits = nameof(ShowDigits), NewDigits = nameof(NewDigits), RetryMonitor = nameof(RetryMonitor), Skip = nameof(Skip),
            Back = nameof(Back), Close = nameof(Close);

        public static object Open(Item? item = null) => With(nameof(Open), item?.ToString());
        public static object UseTv(int index) => With(nameof(UseTv), index);
        public static object UseScreens(int? tv, int[] monitors) =>
            With(nameof(UseScreens), new Dictionary<string, object> { ["tv"] = tv, ["monitors"] = monitors });
        public static object UseMonitorInput(int input) => With(nameof(UseMonitorInput), input);
        public static object UseAddress(string address) => With(nameof(UseAddress), address);
        public static object TryInput(int input) => With(nameof(TryInput), input);
        public static object Join(string digits) => With(nameof(Join), digits);

        public static bool IsOpen(object ask) => Has(ask, nameof(Open));
        public static bool IsJoin(object ask) => Has(ask, nameof(Join));

        static object With(string name, object value) => new Dictionary<string, object> { [name] = value };
        static bool Has(object ask, string name) => ask is Dictionary<string, object> value && value.ContainsKey(name);
    }
}
