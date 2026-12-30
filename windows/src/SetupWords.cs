using System;
using static HubClip.Words;

namespace HubClip
{
    /// Keeps the page copy together so it can follow the same steps in both languages.
    static class SetupWords
    {
        public static string Title(SetupView view) => view.Step switch
        {
            Step.Welcome => T("Make the TV follow the hub button", "让电视跟着 Hub 按钮走"),
            Step.TvSearch => T("Looking for your screens", "正在找屏幕"),
            Step.TvFound when view.Tvs.Length + view.Monitors.Length == 1 => T("Found 1 screen", "找到 1 个屏幕"),
            Step.TvFound => string.Format(T("Found {0} screens", "找到 {0} 个屏幕"), view.Tvs.Length + view.Monitors.Length),
            Step.TvAllow => T("Choose Allow with the remote", "用遥控器选“允许”"),
            Step.TvNone => T("No TV found", "没找到电视"),
            Step.Hdmi => T("Are you seeing this window on that TV?", "你正在这台电视上看这个窗口吗？"),
            Step.MonitorInput => T("Are you seeing this window on this monitor?", "你正在这台显示器上看这个窗口吗？"),
            Step.MonitorAllow or Step.MonitorSilent => T("The monitor didn't answer", "显示器没有回应"),
            Step.HdmiPick or Step.MonitorPick => T("Which input is this computer on?", "这台电脑接在哪个口？"),
            Step.HdmiTry => T("Can you see this window on the TV?", "在电视上看到这个窗口了吗？"),
            Step.Learn when view.Presses == 0 => T("Press the hub's button 4 times", "按 4 次 Hub 上的按钮"),
            Step.Learn when view.Settling => T("Got it, one moment", "看到了，稍等一下"),
            Step.Learn => string.Format(T("Press again, {0} to go", "再按一下，还有 {0} 次"), Math.Max(0, 4 - view.Presses)),
            Step.Learned => T("The button is known", "认识这个按钮了"),
            Step.LearnNone => T("The hub did nothing", "没看到 Hub 有动静"),
            Step.LearnTrace => T("This hub's button looks like a pulled cable", "这个 Hub 分不清按按钮和插拔线"),
            Step.Code when view.DigitsOver => T("These digits have run out", "这组数字失效了"),
            Step.Code => T("Remember these 6 digits", "记住这 6 位数字"),
            Step.Join => T("Type the 6 digits from the other computer", "输入另一台显示的 6 位数字"),
            Step.Check => view.Missing switch
            {
                0 => T("Ready", "可以用了"),
                1 => T("1 thing left to set up", "还有 1 项没设置"),
                3 => T("The clipboard is ready", "剪贴板可以用了"),
                var n => string.Format(T("{0} things left to set up", "还有 {0} 项没设置"), n),
            },
        };

        public static string Body(SetupView view) => view.Step switch
        {
            Step.Welcome => T("Have the TV remote at hand. You can skip any step and do it later in Settings.",
                "准备好电视遥控器。每一步都可以跳过，以后在设置里补上。"),
            Step.TvSearch => T("A monitor is found when it is plugged into this computer. A TV must be on and in the same network; LG webOS TVs work for now.",
                "显示器接在这台电脑上就能找到。电视要开着，并且和电脑在同一个网络里，目前支持 LG webOS 电视。"),
            Step.TvFound => T("The screens you choose follow the hub's button.", "选中的屏幕会跟着 Hub 按钮切。"),
            Step.TvAllow => T("The TV is asking whether HubClip may switch its picture. You only allow it once.",
                "电视屏幕上正在问，是否让 HubClip 切换画面。只需要允许这一次。"),
            Step.Hdmi => string.Format(T("The TV says it is showing {0}. If so, this computer is on {0}.",
                "电视说它正在显示 {0}。如果是，这台电脑就接在 {0}。"), view.HdmiName),
            Step.MonitorInput => string.Format(T("{0} says it is showing {1}. If so, this computer is on {1}.",
                "{0} 说它正在显示 {1}。如果是，这台电脑就接在 {1}。"), MonitorName(view), view.MonitorInput.HasValue ? Input(view.MonitorInput.Value) : "?"),
            Step.MonitorPick => string.Format(T("See which socket of {0} the video cable is in; its name is printed next to it.",
                "看看视频线插在 {0} 的哪个口，旁边印着名字。"), MonitorName(view)),
            Step.HdmiPick => T("The number is printed next to the socket. Not sure? Try one; a wrong one switches back by itself.",
                "口的旁边印着数字。不确定就选一个试试，选错了会自动切回来。"),
            Step.HdmiTry => string.Format(T("The TV is now on {0}. If you can't see it, just wait; it switches back.",
                "电视已经切到 {0}。没看到就不用管，会自动切回来。"), view.HdmiName),
            Step.Learn => T("Keyboard and mouse go to the other computer and back, twice. The picture stays here.",
                "键盘鼠标会去另一台再回来，一共两趟。画面一直留在这里。"),
            Step.Learned => T("All four changes agreed. From now on only the button switches the TV, not starting up, plugging in or waking.",
                "四次的变化都一致。以后只有按按钮时电视才会切，开机、插拔线和唤醒都不会。"),
            Step.LearnTrace => T("When it switches away, it leaves no device on this computer. You can use it, but the TV may also switch when you plug the cable back in.",
                "它切走后，在这台电脑上不留下任何设备，看起来就像线被拔掉了。可以照样使用，但重新插线时，电视也可能会切过来。"),
            Step.Code when view.DigitsOver => T("Get new digits, then type them on the other computer.", "换一组数字，再到另一台输入。"),
            Step.Join => T("The TV and button settings come along, and both start sharing the clipboard.",
                "电视和按钮的设置会一起带过来，两台开始共用剪贴板。"),
            Step.Check when view.Screens.Length > 0 && !(view.Screens.Length == 1 && view.Screens[0].IsTv) => view.Screens.Length switch
            {
                1 => T("Press the hub's button, then again. Does the screen follow?", "按一下 Hub 按钮，再按回来，看屏幕跟不跟。"),
                2 => T("Press the hub's button, then again. Do both screens follow?", "按一下 Hub 按钮，再按回来，看两个屏幕跟不跟。"),
                var n => string.Format(T("Press the hub's button, then again. Do all {0} screens follow?", "按一下 Hub 按钮，再按回来，看 {0} 个屏幕跟不跟。"), n),
            },
            Step.Check when view.Missing == 0 => T("Try the hub's button; the TV follows.", "按一下 Hub 按钮试试，电视会跟着切。"),
            Step.Check => T("It works now; the rest can be done later in Settings.", "现在就能用，其余的以后在设置里也能补上。"),
            Step.TvNone or Step.MonitorAllow or Step.MonitorSilent or Step.LearnNone or Step.Code => "",
        };

        public static string[] List(Step step) => step switch
        {
            Step.TvNone => new[]
            {
                T("Is the TV on? It can't be found in standby.", "电视开着吗？待机时找不到它。"),
                T("Are the TV and computer in the same network?", "电视和电脑在同一个网络里吗？"),
                T("Is it an LG webOS TV? Others don't work yet.", "是 LG webOS 电视吗？其他品牌还不支持。"),
            },
            Step.MonitorAllow or Step.MonitorSilent => new[]
            {
                T("In the monitor's own menu, find DDC/CI and turn it on.", "在显示器自己的菜单里，找到 DDC/CI 并打开。"),
                T("Using a dock or an adapter? Try plugging it straight into the computer.", "用了扩展坞或转接线？试试直接接到电脑上。"),
                T("Some monitors can't be switched by a computer, only with their own buttons.", "有的显示器不支持用电脑切换，只能按它自己的按钮。"),
            },
            Step.LearnNone => new[]
            {
                T("Are the hub's two cables in the two computers?", "Hub 的两根线，分别插在两台电脑上了吗？"),
                T("Is the other computer on?", "另一台电脑开着吗？"),
                T("Was it the button that switches computers? Some hubs also have a power button.", "按的是切换电脑的按钮吗？有的 Hub 还有电源键。"),
            },
            Step.Code => new[]
            {
                T("Press the hub's button to take keyboard and mouse to the other computer.", "按 Hub 按钮，把键盘鼠标切到另一台。"),
                T("Switch the TV there with the remote, just this once.", "用遥控器把电视也切过去，只需要这一次。"),
                T("Open HubClip there and choose Join the other computer.", "在那台打开 HubClip，点“加入另一台”。"),
            },
            Step.Welcome or Step.TvSearch or Step.TvFound or Step.TvAllow or Step.Hdmi or Step.HdmiPick or Step.HdmiTry
                or Step.MonitorInput or Step.MonitorPick or Step.Learn or Step.Learned or Step.LearnTrace or Step.Join or Step.Check => Array.Empty<string>(),
        };

        public static string Problem(SetupView view) => view.Trouble switch
        {
            Trouble.None => "",
            Trouble.NotAllowed => T("The TV didn't allow it. You can connect again.", "电视没有允许，可以再连接一次。"),
            Trouble.TvUnreachable => T("Can't reach that TV. Check the address.", "连不上这台电视，检查一下地址。"),
            Trouble.WrongDigits when view.TriesLeft == 1 => T("Wrong digits, 1 try left.", "数字不对，还可以试 1 次。"),
            Trouble.WrongDigits when view.TriesLeft.HasValue =>
                string.Format(T("Wrong digits, {0} tries left.", "数字不对，还可以试 {0} 次。"), view.TriesLeft.Value),
            Trouble.DigitsOver => T("These digits no longer work. Get new ones.", "这组数字不能用了，请换一组。"),
            Trouble.NoPeer => T("Can't find the other computer. Is it still showing digits?", "没找到另一台。它还在显示数字吗？"),
            Trouble.CouldNotSave => T("Couldn't save the settings. Try again.", "没能保存设置，请再试一次。"),
            Trouble.MonitorsAlike => T("Two monitors look exactly the same, so HubClip can't tell them apart.", "有两台显示器一模一样，HubClip 分不清。"),
            Trouble.Other or Trouble.WrongDigits => T("That didn't work. Try again.", "没有成功，请再试一次。"),
        };

        static string MonitorName(SetupView view) => view.Monitor ?? T("the monitor", "显示器");

        /// A monitor's input, by the name printed next to the socket. The same as `monitor::input_name` in the core.
        public static string Input(int code, bool brief = false) => code switch
        {
            0x0f => (brief ? "DP" : "DisplayPort") + " 1",
            0x10 => (brief ? "DP" : "DisplayPort") + " 2",
            0x11 => "HDMI 1",
            0x12 => "HDMI 2",
            0x1b => "USB-C",
            _ => string.Format(T("Input {0}", "输入 {0}"), code),
        };

        public static string InputOf(ScreenInfo screen) => screen.IsTv ? "HDMI " + screen.Input : Input(screen.Input);
    }
}
