//! The window owns the words so that the service can send just the step and facts.
use hubclip_core::{
    local::{ScreenId, ScreenInfo},
    monitor,
    setup::{Step, Trouble, View},
};

/// The digits have ended, so the screen says only how to get new ones.
pub(crate) fn digits_over(v: &View) -> bool {
    v.step == Step::Code && v.digits.is_none() && v.trouble == Some(Trouble::DigitsOver)
}

#[derive(Clone, Copy)]
pub(crate) struct Words(pub bool);

impl Words {
    pub fn t(self, en: &'static str, zh: &'static str) -> &'static str {
        if self.0 { zh } else { en }
    }

    pub fn here(self) -> &'static str {
        self.t("This PC", "这台 PC")
    }
    pub fn there(self) -> &'static str {
        self.t("Other one", "另一台")
    }

    pub fn title(self, v: &View) -> String {
        use Step::*;
        match v.step {
            Welcome => self.t("Make the TV follow the hub button", "让电视跟着 Hub 按钮走"),
            TvSearch => self.t("Looking for your screens", "正在找屏幕"),
            TvFound => {
                let n = v.tvs.len() + v.monitors.len();
                return self
                    .t(
                        if n == 1 {
                            "Found 1 screen"
                        } else {
                            "Found {n} screens"
                        },
                        "找到 {n} 个屏幕",
                    )
                    .replace("{n}", &n.to_string());
            }
            TvAllow => self.t("Choose Allow with the remote", "用遥控器选“允许”"),
            TvNone => self.t("No TV found", "没找到电视"),
            Hdmi => self.t(
                "Are you seeing this window on that TV?",
                "你正在这台电视上看这个窗口吗？",
            ),
            MonitorAllow => self.t("Let HubClip switch your monitor", "允许 HubClip 切换显示器"),
            MonitorInput => self.t(
                "Are you seeing this window on this monitor?",
                "你正在这台显示器上看这个窗口吗？",
            ),
            MonitorSilent => self.t("The monitor didn't answer", "显示器没有回应"),
            HdmiPick | MonitorPick => {
                self.t("Which input is this computer on?", "这台电脑接在哪个口？")
            }
            HdmiTry => self.t(
                "Can you see this window on the TV?",
                "在电视上看到这个窗口了吗？",
            ),
            Learn if v.presses == 0 => {
                self.t("Press the hub's button 4 times", "按 4 次 Hub 上的按钮")
            }
            Learn if v.settling => self.t("Got it, one moment", "看到了，稍等一下"),
            Learn => {
                return self
                    .t("Press again, {n} to go", "再按一下，还有 {n} 次")
                    .replace("{n}", &4_u8.saturating_sub(v.presses).to_string());
            }
            Learned => self.t("The button is known", "认识这个按钮了"),
            LearnNone => self.t("The hub did nothing", "没看到 Hub 有动静"),
            LearnTrace => self.t(
                "This hub's button looks like a pulled cable",
                "这个 Hub 分不清按按钮和插拔线",
            ),
            Code if digits_over(v) => self.t("These digits have run out", "这组数字失效了"),
            Code => self.t("Remember these 6 digits", "记住这 6 位数字"),
            Join => self.t(
                "Type the 6 digits from the other computer",
                "输入另一台显示的 6 位数字",
            ),
            Check => match missing(v) {
                0 => self.t("Ready", "可以用了"),
                3 => self.t("The clipboard is ready", "剪贴板可以用了"),
                n => {
                    return self
                        .t(
                            if n == 1 {
                                "1 thing left to set up"
                            } else {
                                "{n} things left to set up"
                            },
                            "还有 {n} 项没设置",
                        )
                        .replace("{n}", &n.to_string());
                }
            },
        }
        .into()
    }

    pub fn body(self, v: &View) -> String {
        use Step::*;
        let text = match v.step {
            Welcome => self.t("Have the TV remote at hand. You can skip any step and do it later in Settings.", "准备好电视遥控器。每一步都可以跳过，以后在设置里补上。"),
            TvSearch => self.t("A monitor is found when it is plugged into this computer. A TV must be on and in the same network; LG webOS TVs work for now.", "显示器接在这台电脑上就能找到。电视要开着，并且和电脑在同一个网络里，目前支持 LG webOS 电视。"),
            TvFound => self.t("The screens you choose follow the hub's button.", "选中的屏幕会跟着 Hub 按钮切。"),
            MonitorAllow => self.t("Ubuntu doesn't let apps control monitors by default. When you choose Allow, the system asks for an administrator password once, and not again.", "Ubuntu 默认不让软件控制显示器。点“允许”以后，系统会要一次管理员密码，以后不再问。"),
            MonitorInput => self.t("{name} says it is showing {input}. If so, this computer is on {input}.", "{name} 说它正在显示 {input}。如果是，这台电脑就接在 {input}。"),
            MonitorPick => self.t("See which socket of {name} the video cable is in; its name is printed next to it.", "看看视频线插在 {name} 的哪个口，旁边印着名字。"),
            TvAllow => self.t("The TV is asking whether HubClip may switch its picture. You only allow it once.", "电视屏幕上正在问，是否让 HubClip 切换画面。只需要允许这一次。"),
            Hdmi => self.t("The TV says it is showing {HDMI}. If so, this computer is on {HDMI}.", "电视说它正在显示 {HDMI}。如果是，这台电脑就接在 {HDMI}。"),
            HdmiPick => self.t("The number is printed next to the socket. Not sure? Try one; a wrong one switches back by itself.", "口的旁边印着数字。不确定就选一个试试，选错了会自动切回来。"),
            HdmiTry => self.t("The TV is now on {HDMI}. If you can't see it, just wait; it switches back.", "电视已经切到 {HDMI}。没看到就不用管，会自动切回来。"),
            Learn => self.t("Keyboard and mouse go to the other computer and back, twice. The picture stays here.", "键盘鼠标会去另一台再回来，一共两趟。画面一直留在这里。"),
            Learned => self.t("All four changes agreed. From now on only the button switches the TV, not starting up, plugging in or waking.", "四次的变化都一致。以后只有按按钮时电视才会切，开机、插拔线和唤醒都不会。"),
            LearnTrace => self.t("When it switches away, it leaves no device on this computer. You can use it, but the TV may also switch when you plug the cable back in.", "它切走后，在这台电脑上不留下任何设备，看起来就像线被拔掉了。可以照样使用，但重新插线时，电视也可能会切过来。"),
            Code if digits_over(v) => self.t("Get new digits, then type them on the other computer.", "换一组数字，再到另一台输入。"),
            Join => self.t("The TV and button settings come along, and both start sharing the clipboard.", "电视和按钮的设置会一起带过来，两台开始共用剪贴板。"),
            Check if lone_tv(v) && missing(v) == 0 => self.t("Try the hub's button; the TV follows.", "按一下 Hub 按钮试试，电视会跟着切。"),
            Check if !lone_tv(v) && !v.screens.is_empty() => {
                let n = v.screens.len();
                return match n {
                    1 => self.t("Press the hub's button, then again. Does the screen follow?", "按一下 Hub 按钮，再按回来，看屏幕跟不跟。").into(),
                    2 => self.t("Press the hub's button, then again. Do both screens follow?", "按一下 Hub 按钮，再按回来，看两个屏幕跟不跟。").into(),
                    _ => self.t("Press the hub's button, then again. Do all {n} screens follow?", "按一下 Hub 按钮，再按回来，看 {n} 个屏幕跟不跟。").replace("{n}", &n.to_string()),
                };
            }
            Check => self.t("It works now; the rest can be done later in Settings.", "现在就能用，其余的以后在设置里也能补上。"),
            TvNone | LearnNone | Code | MonitorSilent => "",
        };
        if matches!(v.step, Hdmi | HdmiTry) {
            text.replace("{HDMI}", &hdmi(v))
        } else if matches!(v.step, MonitorInput | MonitorPick) {
            let input = v
                .monitor_input
                .map_or_else(|| "?".into(), |n| self.monitor_input(n, false));
            text.replace("{input}", &input).replace(
                "{name}",
                v.monitor
                    .as_deref()
                    .unwrap_or(self.t("the monitor", "显示器")),
            )
        } else {
            text.into()
        }
    }

    pub fn list(self, step: Step) -> [&'static str; 3] {
        match step {
            Step::TvNone => [
                self.t("Is the TV on? It can't be found in standby.", "电视开着吗？待机时找不到它。"),
                self.t("Are the TV and computer in the same network?", "电视和电脑在同一个网络里吗？"),
                self.t("Is it an LG webOS TV? Others don't work yet.", "是 LG webOS 电视吗？其他品牌还不支持。"),
            ],
            Step::MonitorSilent => [
                self.t("In the monitor's own menu, find DDC/CI and turn it on.", "在显示器自己的菜单里，找到 DDC/CI 并打开。"),
                self.t("Using a dock or an adapter? Try plugging it straight into the computer.", "用了扩展坞或转接线？试试直接接到电脑上。"),
                self.t("Some monitors can't be switched by a computer, only with their own buttons.", "有的显示器不支持用电脑切换，只能按它自己的按钮。"),
            ],
            Step::LearnNone => [
                self.t("Are the hub's two cables in the two computers?", "Hub 的两根线，分别插在两台电脑上了吗？"),
                self.t("Is the other computer on?", "另一台电脑开着吗？"),
                self.t("Was it the button that switches computers? Some hubs also have a power button.", "按的是切换电脑的按钮吗？有的 Hub 还有电源键。"),
            ],
            Step::Code => [
                self.t("Press the hub's button to take keyboard and mouse to the other computer.", "按 Hub 按钮，把键盘鼠标切到另一台。"),
                self.t("Switch the TV there with the remote, just this once.", "用遥控器把电视也切过去，只需要这一次。"),
                self.t("Open HubClip there and choose Join the other computer.", "在那台打开 HubClip，点“加入另一台”。"),
            ],
            _ => unreachable!(),
        }
    }

    pub fn trouble(self, trouble: Trouble) -> String {
        match trouble {
            Trouble::NotAllowed => self.t(
                "The TV didn't allow it. You can connect again.",
                "电视没有允许，可以再连接一次。",
            ),
            Trouble::TvUnreachable => self.t(
                "Can't reach that TV. Check the address.",
                "连不上这台电视，检查一下地址。",
            ),
            Trouble::WrongDigits { tries_left } => {
                return self
                    .t(
                        if tries_left == 1 {
                            "Wrong digits, 1 try left."
                        } else {
                            "Wrong digits, {n} tries left."
                        },
                        "数字不对，还可以试 {n} 次。",
                    )
                    .replace("{n}", &tries_left.to_string());
            }
            Trouble::DigitsOver => self.t(
                "These digits no longer work. Get new ones.",
                "这组数字不能用了，请换一组。",
            ),
            Trouble::NoPeer => self.t(
                "Can't find the other computer. Is it still showing digits?",
                "没找到另一台。它还在显示数字吗？",
            ),
            Trouble::CouldNotSave => self.t(
                "Couldn't save the settings. Try again.",
                "没能保存设置，请再试一次。",
            ),
            Trouble::MonitorsAlike => self.t(
                "Two monitors look exactly the same, so HubClip can't tell them apart.",
                "有两台显示器一模一样，HubClip 分不清。",
            ),
            Trouble::Other => self.t("That didn't work. Try again.", "没有成功，请再试一次。"),
        }
        .into()
    }

    pub fn monitor_input(self, input: u8, short: bool) -> String {
        match monitor::input_name(input) {
            Some(name) if short => name.replace("DisplayPort", "DP"),
            Some(name) => name.into(),
            None => format!("{} {input}", self.t("Input", "输入")),
        }
    }

    pub fn screen_input(self, screen: &ScreenInfo) -> String {
        match screen.screen {
            ScreenId::Tv => format!("HDMI {}", screen.input),
            ScreenId::Monitor(_) => self.monitor_input(screen.input, false),
        }
    }
}

pub(crate) fn hdmi(v: &View) -> String {
    v.input.map_or_else(|| "?".into(), |n| format!("HDMI {n}"))
}

pub(crate) fn lone_tv(v: &View) -> bool {
    match v.screens.as_slice() {
        [] => v.tv.is_some() && v.done.tv,
        [screen] => screen.screen == ScreenId::Tv,
        _ => false,
    }
}

pub(crate) fn missing(v: &View) -> usize {
    [
        !v.screens.is_empty() || (v.done.tv && v.done.input),
        v.done.hub,
        v.done.peer,
    ]
    .into_iter()
    .filter(|done| !done)
    .count()
}
