using System;
using System.Collections.Generic;
using System.Linq;
using static HubClip.Words;

namespace HubClip
{
    /// Keeps the same actions available to the footer, fields and keyboard.
    sealed class SetupActions
    {
        public enum Editor { None, Address, Port, Digits }

        public readonly SetupModel Model;
        public string Address = "";
        public int Port = 1;
        /// One TV at most, and any number of monitors.
        public int? ChosenTv { get; private set; }
        public readonly SortedSet<int> ChosenMonitors = new SortedSet<int>();
        public readonly string[] Digits = new string[6];
        public bool Login, LoginFailed;

        public SetupActions(SetupModel model) { Model = model; ChooseAll(); }

        SetupView View => Model.View;

        public Editor FirstEditor => View.Step switch
        {
            Step.TvNone => Editor.Address,
            Step.HdmiPick or Step.MonitorPick => Editor.Port,
            Step.Join => Editor.Digits,
            Step.Welcome or Step.TvSearch or Step.TvFound or Step.TvAllow or Step.Hdmi or Step.HdmiTry
                or Step.MonitorAllow or Step.MonitorInput or Step.MonitorSilent or Step.Learn or Step.Learned or Step.LearnNone or Step.LearnTrace or Step.Code or Step.Check => Editor.None,
        };

        public bool HasBack => View.Step switch
        {
            Step.TvSearch or Step.TvFound or Step.TvAllow or Step.TvNone or Step.HdmiPick or Step.HdmiTry
                or Step.MonitorAllow or Step.MonitorPick or Step.MonitorSilent
                or Step.Learn or Step.LearnNone or Step.Code or Step.Join or Step.Check => true,
            Step.Welcome or Step.Hdmi or Step.MonitorInput or Step.Learned or Step.LearnTrace => false,
        };

        public string Skip => View.Step switch
        {
            Step.HdmiTry or Step.Learned or Step.Check => null,
            Step.Welcome => T("Just use the clipboard here", "先只用这台的剪贴板"),
            Step.MonitorAllow or Step.MonitorInput or Step.MonitorPick or Step.MonitorSilent => T("Skip This One", "跳过这台"),
            Step.LearnTrace => T("Don't follow the button", "不跟随按钮"),
            Step.TvSearch or Step.TvFound or Step.TvAllow or Step.TvNone or Step.Hdmi or Step.HdmiPick
                or Step.Learn or Step.LearnNone or Step.Code or Step.Join => T("Skip This Step", "跳过这步"),
        };

        public (string Label, Action Go) Primary(Action close) => View.Step switch
        {
            Step.TvFound => (T("Continue", "继续"), () => Model.Send(Chosen)),
            Step.TvNone when string.IsNullOrWhiteSpace(Address) => (T("Search Again", "再找一次"), () => Model.Send(Asks.FindTv)),
            Step.TvNone => (T("Connect", "连接"), () => Model.Send(Asks.UseAddress(Address.Trim()))),
            Step.Hdmi or Step.MonitorInput => (T("Yes", "对"), () => Model.Send(Asks.ConfirmInput)),
            Step.HdmiPick => (T("Switch and See", "切过去试试"), () => Model.Send(Asks.TryInput(Port))),
            Step.MonitorPick => (T("Use This One", "就用这个"), () => Model.Send(Asks.UseMonitorInput(SelectedPort ?? 0))),
            Step.MonitorAllow or Step.MonitorSilent => (T("Try Again", "再试一次"), () => Model.Send(Asks.RetryMonitor)),
            Step.HdmiTry => (T("I See It", "看到了"), () => Model.Send(Asks.SawIt)),
            Step.LearnNone => (T("Press Again", "重新按一遍"), () => Model.Send(Asks.Learn)),
            Step.Learned => (T("Continue", "继续"), () => Model.Send(Asks.ShowDigits)),
            Step.LearnTrace => (T("Use It Anyway", "照样使用"), () => Model.Send(Asks.AcceptReplug)),
            Step.Code when View.DigitsOver => (T("New Digits", "换一组数字"), () => Model.Send(Asks.NewDigits)),
            Step.Join => (T("Join", "加入"), () => Model.Send(Asks.Join(string.Concat(Digits)))),
            Step.Check => (T("Done", "完成"), close),
            Step.Welcome or Step.TvSearch or Step.TvAllow or Step.Learn or Step.Code => (null, null),
        };

        public (string Label, object Ask) Secondary => View.Step switch
        {
            Step.Hdmi or Step.MonitorInput => (T("No, let me choose", "不是，我来选"), Asks.PickInput),
            Step.Learned => (T("Press Again", "重新按一遍"), Asks.Learn),
            Step.Code when !View.DigitsOver => (T("New Digits", "换一组数字"), Asks.NewDigits),
            Step.Welcome or Step.TvSearch or Step.TvFound or Step.TvAllow or Step.TvNone or Step.HdmiPick
                or Step.HdmiTry or Step.MonitorAllow or Step.MonitorPick or Step.MonitorSilent or Step.Learn or Step.LearnNone or Step.LearnTrace or Step.Code or Step.Join or Step.Check => (null, null),
        };

        public bool PrimaryEnabled
        {
            get
            {
                if (Model.Locked || View.MonitorBusy) return false;
                if (View.Step == Step.TvFound) return ChosenTv.HasValue || ChosenMonitors.Count > 0;
                if (View.Step == Step.MonitorPick) return SelectedPort.HasValue;
                return FirstEditor != Editor.Digits || Digits.All(d => !string.IsNullOrEmpty(d));
            }
        }

        public int[] Ports => View.Step == Step.MonitorPick ? View.MonitorInputs : new[] { 1, 2, 3, 4 };

        /// The inputs a monitor lists can arrive after its page.
        public int? SelectedPort
        {
            get
            {
                var ports = Ports;
                if (ports.Contains(Port)) return Port;
                if (View.MonitorInput is int shown && ports.Contains(shown)) return shown;
                return ports.Length > 0 ? ports[0] : (int?)null;
            }
        }

        object Chosen => ChosenTv is int tv && View.Monitors.Length == 0
            ? Asks.UseTv(tv) : Asks.UseScreens(ChosenTv, ChosenMonitors.ToArray());

        /// What is chosen, the TV first.
        public (bool Tv, string Name)[] ChosenScreens =>
            View.Tvs.Where((name, i) => i == ChosenTv).Select(name => (true, name))
                .Concat(View.Monitors.Where((name, i) => ChosenMonitors.Contains(i)).Select(name => (false, name))).ToArray();

        public void ChooseAll()
        {
            ChosenTv = View.Tvs.Length > 0 ? 0 : (int?)null;
            ChosenMonitors.Clear();
            for (var i = 0; i < View.Monitors.Length; i++) ChosenMonitors.Add(i);
        }

        public void ChooseNothing()
        {
            ChosenTv = null;
            ChosenMonitors.Clear();
        }

        public void Toggle(bool tv, int index)
        {
            if (tv) ChosenTv = ChosenTv == index ? (int?)null : index;
            else if (!ChosenMonitors.Remove(index)) ChosenMonitors.Add(index);
        }

        public string Problem
        {
            get
            {
                if (Model.Failed) return T("HubClip isn't answering. Trying again.", "HubClip 没有回应，正在重试。");
                if (View.DigitsOver) return "";
                var problem = SetupWords.Problem(View);
                return problem.Length == 0 && ShowsLogin && LoginFailed
                    ? T("Couldn't save the settings. Try again.", "没能保存设置，请再试一次。") : problem;
            }
        }

        public bool ShowsLogin => View.Step switch
        {
            Step.Check => true,
            Step.Welcome or Step.TvSearch or Step.TvFound or Step.TvAllow or Step.TvNone or Step.Hdmi or Step.HdmiPick
                or Step.HdmiTry or Step.MonitorAllow or Step.MonitorInput or Step.MonitorPick or Step.MonitorSilent
                or Step.Learn or Step.Learned or Step.LearnNone or Step.LearnTrace or Step.Code or Step.Join => false,
        };

        public void ResetEditor()
        {
            if (View.Step == Step.TvFound) ChooseAll();
            switch (FirstEditor)
            {
                case Editor.Address: Address = ""; break;
                case Editor.Port when View.Step == Step.MonitorPick: Port = View.MonitorInput ?? 0; break;
                case Editor.Port: Port = Math.Max(1, Math.Min(4, View.Input ?? 1)); break;
                case Editor.Digits: Array.Clear(Digits, 0, Digits.Length); break;
            }
        }
    }
}
