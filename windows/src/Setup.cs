using System;
using System.Collections.Generic;
using System.Linq;

namespace HubClip
{
    enum Step
    {
        Welcome, TvSearch, TvFound, TvAllow, TvNone, Hdmi, HdmiPick, HdmiTry,
        Learn, Learned, LearnNone, LearnTrace, Code, Join, Check,
    }

    enum Item { Tv, Input, Hub, Peer }

    enum Trouble
    {
        None, NotAllowed, TvUnreachable, WrongDigits, DigitsOver, NoPeer, CouldNotSave, Other,
    }

    enum SetupSide { Here, Away, Absent }

    struct SetupDone
    {
        public bool Tv, Input, Hub, Peer;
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

        public bool DigitsOver => Step switch
        {
            Step.Code when Digits == null => Trouble switch
            {
                Trouble.DigitsOver => true,
                Trouble.None or Trouble.NotAllowed or Trouble.TvUnreachable or Trouble.WrongDigits
                    or Trouble.NoPeer or Trouble.CouldNotSave or Trouble.Other => false,
            },
            Step.Welcome or Step.TvSearch or Step.TvFound or Step.TvAllow or Step.TvNone or Step.Hdmi or Step.HdmiPick
                or Step.HdmiTry or Step.Learn or Step.Learned or Step.LearnNone or Step.LearnTrace or Step.Code or Step.Join or Step.Check => false,
        };

        public string TvName => Step switch
        {
            Step.TvFound => Tvs.FirstOrDefault() ?? Tv ?? "",
            Step.Welcome or Step.TvSearch or Step.TvAllow or Step.TvNone or Step.Hdmi or Step.HdmiPick
                or Step.HdmiTry or Step.Learn or Step.Learned or Step.LearnNone or Step.LearnTrace or Step.Code or Step.Join or Step.Check => Tv ?? "",
        };
        public string HdmiName => Input.HasValue ? "HDMI " + Input.Value : "?";
        public bool[] Checked => new[] { Done.Tv, Done.Tv && Done.Input, Done.Hub, Done.Peer };
        public int Missing => Checked.Count(done => !done);

        public SetupView Clone()
        {
            var copy = (SetupView)MemberwiseClone();
            copy.Tvs = (string[])Tvs.Clone();
            return copy;
        }

        public bool Same(SetupView other) => other != null
            && Step == other.Step && Joined == other.Joined && Tvs.SequenceEqual(other.Tvs)
            && Tv == other.Tv && Input == other.Input && SecondsLeft == other.SecondsLeft
            && Presses == other.Presses && Settling == other.Settling && Side == other.Side
            && Digits == other.Digits && Joining == other.Joining && Peer == other.Peer
            && Done.Tv == other.Done.Tv && Done.Input == other.Done.Input
            && Done.Hub == other.Done.Hub && Done.Peer == other.Done.Peer
            && Replug == other.Replug && Trouble == other.Trouble && TriesLeft == other.TriesLeft;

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
            ShowDigits = nameof(ShowDigits), NewDigits = nameof(NewDigits), Skip = nameof(Skip),
            Back = nameof(Back), Close = nameof(Close);

        public static object Open(Item? item = null) => With(nameof(Open), item?.ToString());
        public static object UseTv(int index) => With(nameof(UseTv), index);
        public static object UseAddress(string address) => With(nameof(UseAddress), address);
        public static object TryInput(int input) => With(nameof(TryInput), input);
        public static object Join(string digits) => With(nameof(Join), digits);

        public static bool IsOpen(object ask) => Has(ask, nameof(Open));
        public static bool IsJoin(object ask) => Has(ask, nameof(Join));

        static object With(string name, object value) => new Dictionary<string, object> { [name] = value };
        static bool Has(object ask, string name) => ask is Dictionary<string, object> value && value.ContainsKey(name);
    }
}
