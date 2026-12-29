using System;
using System.Globalization;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Shapes;
using static HubClip.SetupControls;
using static HubClip.Words;

namespace HubClip
{
    /// Each step builds its controls once, then updates its changing values in place.
    sealed partial class SetupPages
    {
        readonly SetupActions actions;
        readonly Action close;
        readonly bool sample;
        readonly TextBlock title, body, trouble;
        readonly Button back, skip, second, primary;
        readonly Grid backFrame, skipFrame, secondFrame, primaryFrame;
        readonly Action refresh;
        Control first;

        public StackPanel Page { get; } = new StackPanel { Margin = new Thickness(6, 18, 6, 4) };
        public Grid Footer { get; } = new Grid { Height = 44 };
        public RadioButton[] Ports { get; private set; }
        public TextBox[] DigitBoxes { get; private set; }
        public CheckBox LoginSwitch { get; private set; }
        public event Action LoginChanged;
        public Control First => new Control[] { first, primary, second, back }.FirstOrDefault(
            control => control != null && control.IsEnabled && control.IsVisible);
        public string Joining => actions.FirstEditor == SetupActions.Editor.Digits && actions.Model.Locked
            ? T("Joining", "正在加入") : "";

        SetupView View => actions.Model.View;
        bool Locked => actions.Model.Locked;

        public SetupPages(SetupActions actions, Action close, bool sample)
        {
            this.actions = actions;
            this.close = close;
            this.sample = sample;
            title = Heading();
            Page.Children.Add(title);
            body = SetupLook.Text("", 15, 24, FontWeights.Normal, foreground: SetupLook.Dim);
            Add(Page, body, 8);

            refresh = View.Step switch
            {
                Step.Welcome => Welcome(),
                Step.TvFound => Found(),
                Step.TvAllow => Waiting(),
                Step.TvNone => Address(),
                Step.HdmiPick => ChooseInput(),
                Step.HdmiTry => Countdown(),
                Step.Learn => Learn(),
                Step.LearnNone => ShowList(),
                Step.Code => Code(),
                Step.Join => Join(),
                Step.Check => Check(),
                Step.TvSearch or Step.Hdmi or Step.Learned or Step.LearnTrace => null,
            };
            trouble = SetupLook.Text("", 15, 24, SetupLook.Strong);
            Add(Page, trouble, 16);

            back = Capsule(T("Back", "上一步"), () => actions.Model.Send(Asks.Back), sample, Pill.Quiet);
            skip = Capsule("", () => actions.Model.Send(Asks.Skip), sample, Pill.Quiet);
            second = Capsule("", () => actions.Model.Send(actions.Secondary.Ask), sample);
            primary = Capsule("", PressPrimary, sample, Pill.Main);
            backFrame = Wrap(back, 22);
            skipFrame = Wrap(skip, 22);
            secondFrame = Wrap(second, 22);
            primaryFrame = Wrap(primary, 22);
            var left = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Left };
            var right = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right };
            left.Margin = new Thickness(-12, 0, 0, 0);
            backFrame.Margin = new Thickness(0, 0, 6, 0);
            primaryFrame.Margin = new Thickness(6, 0, 0, 0);
            left.Children.Add(backFrame);
            left.Children.Add(skipFrame);
            right.Children.Add(secondFrame);
            right.Children.Add(primaryFrame);
            Footer.Children.Add(left);
            Footer.Children.Add(right);
            Update();
        }

        public void Update()
        {
            ShowText(title, SetupWords.Title(View));
            ShowText(body, SetupWords.Body(View));
            ShowText(trouble, actions.Problem);
            refresh?.Invoke();
            UpdateFooter();
        }

        public void UpdateFooter()
        {
            backFrame.Visibility = Visible(actions.HasBack);
            back.IsEnabled = !Locked;
            SetPill(skip, skipFrame, actions.Skip, !Locked);
            SetPill(second, secondFrame, actions.Secondary.Label, !Locked);
            SetPill(primary, primaryFrame, actions.Primary(close).Label, actions.PrimaryEnabled);
        }

        public void PressPrimary()
        {
            if (!sample && actions.PrimaryEnabled) actions.Primary(close).Go?.Invoke();
        }

        public void Choose(int index)
        {
            actions.Port = index + 1;
            for (var i = 0; i < Ports.Length; i++)
                PaintTile((Border)Ports[i].Content, "HDMI " + (i + 1), i == index);
        }

        static void SetPill(Button button, FrameworkElement frame, string label, bool enabled)
        {
            if (label != null) Rename(button, label);
            frame.Visibility = Visible(label != null);
            button.IsEnabled = enabled;
        }

        static Visibility Visible(bool show) => show ? Visibility.Visible : Visibility.Collapsed;

        static void ShowText(TextBlock text, string value)
        {
            text.Text = value;
            text.Visibility = Visible(value.Length != 0);
        }

        static void Add(StackPanel panel, FrameworkElement part, double top)
        {
            part.Margin = new Thickness(0, top, 0, 0);
            panel.Children.Add(part);
        }

        Action Welcome()
        {
            var start = Card(T("Start here", "从这台开始"), T("Neither computer is set up yet", "两台都还没设置过"),
                true, () => actions.Model.Send(Asks.FindTv), sample);
            var join = Card(T("Join the other computer", "加入另一台"), T("It is set up and shows 6 digits", "另一台已经设置好，正显示 6 位数字"),
                false, () => actions.Model.Send(Asks.GoJoin), sample);
            first = (Control)start.Children[0];
            Add(Page, start, 20);
            Add(Page, join, 10);
            return () => start.IsEnabled = join.IsEnabled = !Locked;
        }

        Action Found()
        {
            var name = SetupLook.Text("", 16, 24, SetupLook.Strong, false);
            var details = new StackPanel();
            details.Children.Add(name);
            details.Children.Add(SetupLook.Text("LG webOS", 14, 21, FontWeights.Normal, false, SetupLook.Dim));
            var mark = new StatusMark(24) { Margin = new Thickness(12, 0, 0, 0), VerticalAlignment = VerticalAlignment.Center };
            mark.Show(Mark.Connected);
            var row = new Grid();
            row.ColumnDefinitions.Add(new ColumnDefinition());
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            row.Children.Add(details);
            Grid.SetColumn(mark, 1);
            row.Children.Add(mark);
            var face = Plate(20, SetupLook.Soft, row);
            face.Padding = new Thickness(20, 14, 20, 14);
            Add(Page, face, 20);

            var other = Capsule(T("Not this one", "不是这台"), () => actions.Model.Send(Asks.NotThisTv), sample, Pill.Quiet);
            var wrapper = Wrap(other, 22);
            wrapper.HorizontalAlignment = HorizontalAlignment.Left;
            wrapper.Margin = new Thickness(8, 8, 0, 0);
            Page.Children.Add(wrapper);
            return () => { name.Text = View.TvName; other.IsEnabled = !Locked; };
        }

        Action Waiting()
        {
            Add(Page, Wait(T("Waiting for the TV", "等电视回答"), SetupLook.Ink), 20);
            return null;
        }

        Action Address()
        {
            Add(Page, List(false), 8);
            var hint = T("Or type the TV's address; its network settings show it", "或者填写电视的地址，在电视的网络设置里能看到");
            Add(Page, SetupLook.Text(hint, 14, 21, FontWeights.Normal, foreground: SetupLook.Dim), 18);
            var box = new TextBox { Text = actions.Address };
            Add(Page, Field(box, hint, T("For example 192.0.2.10", "例如 192.0.2.10")), 6);
            first = box;
            box.TextChanged += (s, e) => { actions.Address = box.Text; UpdateFooter(); };
            return () => box.IsEnabled = !Locked;
        }

        Action ChooseInput()
        {
            var grid = new Grid();
            Ports = new RadioButton[4];
            for (var i = 0; i < Ports.Length; i++)
            {
                var index = i;
                var port = Port("HDMI " + (i + 1), () => { if (!sample) Choose(index); }, sample);
                Ports[i] = port;
                Column(grid, Wrap(port, 20), i, 10);
            }
            var selected = actions.Port - 1;
            first = Ports[selected];
            Ports[selected].IsChecked = true;
            Choose(selected);
            Add(Page, grid, 22);
            return () => grid.IsEnabled = !Locked;
        }

        Action Countdown()
        {
            var count = new Run { FontSize = 44, FontWeight = SetupLook.Strong };
            var line = SetupLook.Text("", 15, 52, FontWeights.Normal, false);
            Typography.SetNumeralAlignment(line, FontNumeralAlignment.Tabular);
            line.Inlines.Add(count);
            line.Inlines.Add(new InlineUIContainer(new Border { Width = 10 }));
            line.Inlines.Add(new Run(T("seconds until it switches back", "秒后切回")));
            Add(Page, line, 22);
            return () => count.Text = View.SecondsLeft.ToString(CultureInfo.InvariantCulture);
        }

        Action Learn()
        {
            var grid = new Grid();
            var tiles = new Border[4];
            for (var i = 0; i < tiles.Length; i++)
            {
                tiles[i] = Tile(60);
                Column(grid, tiles[i], i, 10);
            }
            Add(Page, grid, 22);
            Add(Page, SetupLook.Text(T("HubClip only watches which USB devices change. It sends the hub nothing.",
                "HubClip 只看 USB 设备的变化，不向 Hub 发送任何指令。"), 14, 21, FontWeights.Normal, foreground: SetupLook.Dim), 8);
            return () =>
            {
                for (var i = 0; i < tiles.Length; i++)
                {
                    var done = i < View.Presses;
                    PaintTile(tiles[i], done ? (i % 2 == 0 ? T("Gone", "去了") : T("Back", "回来了"))
                        : (i + 1).ToString(CultureInfo.InvariantCulture), done, !View.Settling && i == View.Presses);
                }
            };
        }

        Action ShowList() { Add(Page, List(false), 8); return null; }

        StackPanel List(bool numbered)
        {
            var list = new StackPanel();
            var entries = SetupWords.List(View.Step);
            var color = numbered ? SetupLook.Ink : SetupLook.Dim;
            for (var i = 0; i < entries.Length; i++)
            {
                var row = new DockPanel();
                FrameworkElement marker;
                if (numbered)
                {
                    var number = SetupLook.Text((i + 1) + ".", 15, 27, FontWeights.Normal, false, color);
                    number.TextAlignment = TextAlignment.Right;
                    number.Width = 18;
                    number.Margin = new Thickness(0, 0, 4, 0);
                    marker = number;
                }
                else
                {
                    marker = new Ellipse { Width = 6, Height = 6, Fill = color, Margin = new Thickness(5, 11, 9, 0),
                        VerticalAlignment = VerticalAlignment.Top };
                }
                DockPanel.SetDock(marker, Dock.Left);
                row.Children.Add(marker);
                row.Children.Add(SetupLook.Text(entries[i], 15, 27, FontWeights.Normal, foreground: color));
                list.Children.Add(row);
            }
            return list;
        }

        Action Code()
        {
            var content = new StackPanel();
            var row = new Grid { Height = 60 };
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            row.ColumnDefinitions.Add(new ColumnDefinition());
            var digits = new CodeText
            {
                FontFamily = Look.Font, FontSize = 50, FontWeight = SetupLook.Strong, Foreground = SetupLook.Ink,
                LineHeight = 60, LineStackingStrategy = LineStackingStrategy.BlockLineHeight,
            };
            Typography.SetNumeralAlignment(digits, FontNumeralAlignment.Tabular);
            row.Children.Add(digits);
            var note = SetupLook.Text(T("Good for 10 minutes, once", "10 分钟内有效，只能用一次"),
                14, 21, FontWeights.Normal, foreground: SetupLook.Dim);
            note.TextAlignment = TextAlignment.Right;
            note.VerticalAlignment = VerticalAlignment.Bottom;
            note.Margin = new Thickness(12, 0, 0, 9);
            Grid.SetColumn(note, 1);
            row.Children.Add(note);
            content.Children.Add(row);
            Add(content, List(true), 4);
            var wait = new StackPanel();
            wait.Children.Add(Wait(T("Waiting for the other computer", "等另一台加入"), SetupLook.Dim));
            Add(wait, SetupLook.Text(T("When Windows asks whether HubClip may use the network, choose Allow.",
                "Windows 问是否允许 HubClip 使用网络时，请选“允许”。"), 15, 24, FontWeights.Medium), 4);
            Add(content, wait, 6);
            Add(Page, content, 8);
            string shown = null;
            return () =>
            {
                var code = View.Digits;
                content.Visibility = Visible(!View.DigitsOver);
                note.Visibility = wait.Visibility = Visible(code != null);
                var plain = code?.Length == 6 ? code.Insert(3, " ") : "";
                if (shown == plain) return;
                shown = plain;
                digits.Inlines.Clear();
                for (var i = 0; i < plain.Length; i++)
                {
                    if (i > 0) digits.Inlines.Add(new InlineUIContainer(new Border { Width = 3 }));
                    digits.Inlines.Add(new Run(plain[i].ToString()));
                }
                AutomationProperties.SetName(digits, plain);
            };
        }

        // Keep digits readable through UI Automation without putting them in diagnostic text.
        sealed class CodeText : TextBlock
        {
            public override string ToString() => nameof(CodeText);
        }

        StackPanel Wait(string label, Brush foreground)
        {
            var row = new StackPanel { Orientation = Orientation.Horizontal };
            var dot = Pulse(sample);
            dot.Margin = new Thickness(0, 0, 10, 0);
            row.Children.Add(dot);
            row.Children.Add(SetupLook.Text(label, 15, 24, FontWeights.Normal, foreground: foreground));
            return row;
        }

        static void Column(Grid grid, FrameworkElement item, int index, double gap)
        {
            if (index > 0) grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(gap) });
            grid.ColumnDefinitions.Add(new ColumnDefinition());
            Grid.SetColumn(item, index * 2);
            grid.Children.Add(item);
        }
    }
}
