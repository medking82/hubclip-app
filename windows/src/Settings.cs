using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using Path = System.Windows.Shapes.Path;
using static HubClip.Words;

namespace HubClip
{
    sealed class Settings : Window
    {
        public const int ViewWidth = 516;
        static readonly string[] Languages = { "System", "Chinese", "English" };
        readonly Action<double> tint;
        readonly Action<Window, bool> previewPanel;
        readonly bool snapshot;
        readonly Action<Item?> openSetup;
        Border sampleTint;
        /// As shown, and as last saved.
        Preferences preferences, kept;
        StackPanel cards, appearance;
        FrameworkElement clipboard, updates, linked;
        TextBlock linkState, updateState;
        StackPanel screens;
        string shownScreens;
        Action showScreens;
        bool saving, pairing, clearing, closing, changing;
        CheckBox login;

        public Settings(Action<double> tint = null, Action<Window, bool> previewPanel = null, bool snapshot = false, Action<Item?> openSetup = null)
        {
            this.tint = tint;
            this.previewPanel = previewPanel;
            this.snapshot = snapshot;
            this.openSetup = openSetup;
            preferences = kept = Core.State.Preferences;
            Width = ViewWidth + 16;
            SizeToContent = SizeToContent.Height;
            // It opens in the middle of the screen the pointer is on.
            Native.GetCursorPos(out var at);
            Limit(at);
            ResizeMode = ResizeMode.NoResize;
            WindowStartupLocation = WindowStartupLocation.CenterScreen;
            Background = Look.Paper;
            FontFamily = Look.Font;
            UseLayoutRounding = true;
            Build();
            if (snapshot) return;
            Closing += (s, e) => { if (!closing) { e.Cancel = true; Hide(); } };
            // Windows can switch it off too, in Task Manager.
            Activated += (s, e) => login.IsChecked = WindowsInstall.StartsAtLogin;
            Deactivated += (s, e) => previewPanel?.Invoke(this, false);
            LocationChanged += (s, e) =>
            {
                previewPanel?.Invoke(this, false);
                if (Native.GetWindowRect(new WindowInteropHelper(this).Handle, out var box))
                    Limit(new Native.Dot { X = box.Left + box.Width / 2, Y = box.Top + box.Height / 2 });
            };
            IsVisibleChanged += (s, e) => { if (!IsVisible) previewPanel?.Invoke(this, false); };
            Look.Changed += Theme;
            Core.Updated += Status;
            Closed += (s, e) => { Look.Changed -= Theme; Core.Updated -= Status; };
        }

        void Limit(Native.Dot at)
        {
            var (_, work, scale) = Native.Screen(at);
            MaxHeight = Fit.Settings(new Size(work.Width / scale, work.Height / scale));
        }

        public void Finish() { closing = true; Close(); }

        protected override void OnSourceInitialized(EventArgs e)
        {
            base.OnSourceInitialized(e);
            // With the graphics card this window stayed blank on a laptop with two.
            if (PresentationSource.FromVisual(this) is HwndSource source) source.CompositionTarget.RenderMode = RenderMode.SoftwareOnly;
            Theme();
        }

        void Theme() => Native.DarkTitle(this);

        void Build()
        {
            Title = T("HubClip Settings", "HubClip 设置");
            cards = new StackPanel { Margin = new Thickness(20, 14, 20, 8) };
            var opacity = T("Opacity", "不透明度");
            appearance = Section(T("Appearance", "外观"));
            appearance.Children.Add(Line(opacity, Range(opacity, "%", 0, 100, 1,
                Opaque(preferences), n => Save(p => p.Transparency = 1 - n / 100.0), Preview,
                () => previewPanel?.Invoke(this, true)), T("100% is solid, 0% is clear.", "100% 完全不透明，0% 完全透明。")));
            appearance.Children.Add(PreviewPanel());
            Preview(Opaque(preferences));
            var names = new[] { T("System", "跟随系统"), "简体中文", "English" };
            var languageName = T("Language", "语言");
            Button language = null;
            var selected = Math.Max(0, Array.IndexOf(Languages, preferences.Language));
            language = Button(names[selected] + "  ⌄", () =>
            {
                var menu = Menus.New();
                menu.PlacementTarget = language;
                menu.Placement = PlacementMode.Bottom;
                for (var i = 0; i < Languages.Length; i++)
                {
                    var value = Languages[i];
                    menu.Items.Add(Menus.Item(names[i], () => Save(p => p.Language = value)));
                }
                menu.IsOpen = true;
            });
            AutomationProperties.SetName(language, languageName + " (" + names[selected] + ")");
            appearance.Children.Add(Line(languageName, language));

            var clips = Section(T("Clipboard", "剪贴板"));
            clipboard = clips;
            clips.Children.Add(Line(T("Open the clipboard", "打开剪贴板"), Look.Text("Ctrl+Alt+V", 13, 0.75)));
            var skip = T("Skip passwords", "跳过密码");
            clips.Children.Add(Line(skip, Check(skip, preferences.SkipsPrivate, on => Save(p => p.SkipsPrivate = on)),
                T("Items marked private by password managers are skipped.", "跳过密码管理器标记为私密的内容。")));
            var keep = T("Keep", "保留");
            clips.Children.Add(Line(keep, Range(keep, T("items", "项"), 5, 200, 5, preferences.Limit,
                n => Save(p => p.Limit = n)), T("Pinned items always stay.", "已固定的项目会一直保留。")));
            linkState = Look.Text("", 13, 0.75);
            linked = Line(OtherComputer(), Button(T("Add Another", "再加一台"), () => openSetup?.Invoke(Item.Peer)));
            clips.Children.Add(linked);
            var atLogin = T("Clear at login", "登录时清空");
            clips.Children.Add(Line(atLogin, Check(atLogin, preferences.ClearsAtLogin, on => Save(p => p.ClearsAtLogin = on)),
                T("After each login or restart the history starts empty. Pinned items stay.", "每次登录或重启电脑后，历史从零开始。固定的会保留。")));
            clips.Children.Add(Line((string)null, Button(T("Clear All but Pinned", "清除未固定的项目"), Clear)));

            var system = Section(T("System", "系统"));
            system.Children.Add(Line(T("Setup", "设置向导"), Button(T("Open", "打开"), () => openSetup?.Invoke(null))));
            var start = AtLogin;
            login = Check(start, snapshot || WindowsInstall.StartsAtLogin, on => SetLogin(on));
            system.Children.Add(Line(start, login));
            system.Children.Add(Line((string)null, Button(T("Open Settings Folder", "打开设置文件夹"), OpenFolder)));

            var update = Section(T("Updates", "更新"));
            updates = (FrameworkElement)cards.Children[cards.Children.Count - 1];
            var automatic = T("Update automatically", "自动更新");
            update.Children.Add(Line(automatic, Check(automatic, preferences.Updates, on => Save(p => p.Updates = on)),
                T("Installs new versions while you are not using HubClip.", "在你没有使用 HubClip 时安装新版本。")));
            updateState = Look.Text("", 13, 0.75);
            updateState.TextWrapping = TextWrapping.Wrap;
            var version = new StackPanel();
            version.Children.Add(Look.Text(T("Version", "版本")));
            version.Children.Add(updateState);
            update.Children.Add(Line(version, Button(T("Check Now", "立即检查"), LookForUpdate)));

            var section = Section(T("Screens", "屏幕"));
            screens = new StackPanel();
            section.Children.Add(screens);
            section.Children.Add(Line(T("Add a Screen", "添加屏幕"), Button(T("Search", "查找"), () => openSetup?.Invoke(Item.Screens))));
            (shownScreens, showScreens) = (null, null);
            Status();
            Enabled();
            Content = new ScrollViewer { Focusable = false, Content = cards, Foreground = Look.Ink(), Template = scrollLook, VerticalScrollBarVisibility = ScrollBarVisibility.Auto };
        }

        void Status()
        {
            var state = Core.State;
            linked.Visibility = state.Linked.HasValue ? Visibility.Visible : Visibility.Collapsed;
            linkState.Text = Connection(state.Linked == true);
            updates.Visibility = state.Update != null ? Visibility.Visible : Visibility.Collapsed;
            updateState.Text = UpdateWords(state);
            var now = string.Join("\n", state.Screens.Select(screen => screen.Key + screen.Name));
            if (shownScreens != now)
            {
                (shownScreens, showScreens) = (now, null);
                screens.Children.Clear();
                foreach (var screen in state.Screens) screens.Children.Add(ScreenRow(screen.Key));
            }
            showScreens?.Invoke();
            screens.IsEnabled = !changing && !pairing;
        }

        FrameworkElement ScreenRow(string key)
        {
            var known = Core.State.Screens.First(screen => screen.Key == key);
            var labels = new StackPanel();
            var name = Look.Text(known.Name);
            name.TextTrimming = TextTrimming.CharacterEllipsis;
            var detail = Look.Text("", 13, 0.75);
            detail.TextWrapping = TextWrapping.Wrap;
            var link = Look.Text("", 13, 0.75);
            labels.Children.Add(name);
            labels.Children.Add(detail);
            labels.Children.Add(link);

            var controls = new StackPanel { Orientation = Orientation.Horizontal };
            var pair = Button(T("Pair Again", "重新配对"), Pair);
            var bin = new Path
            {
                Data = Geometry.Parse("M3,5 H15 M7,5 V3 H11 V5 M4.5,5 L5.2,15 H12.8 L13.5,5"), Stroke = Look.Ink(), StrokeThickness = 1.6,
                StrokeStartLineCap = PenLineCap.Round, StrokeEndLineCap = PenLineCap.Round, StrokeLineJoin = PenLineJoin.Round,
                Width = 18, Height = 18, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center,
            };
            var remove = Look.Springy(new Border { Width = 34, Height = 34, CornerRadius = new CornerRadius(17), Background = Brushes.Transparent, Child = bin },
                () => Change(screen => Core.Remove(screen), key));
            remove.Focusable = true;
            remove.Margin = new Thickness(6, 0, 8, 0);
            var removes = T("Remove ", "移除 ") + known.Name;
            remove.ToolTip = removes;
            AutomationProperties.SetName(remove, removes);
            var showing = true;
            var follows = Check(string.Format(T("Let {0} follow the hub's button", "让 {0} 跟着 Hub 按钮切"), known.Name), known.Enabled, on =>
            {
                if (!showing) Change(screen => Core.Enable(screen, on), key);
            });
            controls.Children.Add(pair);
            controls.Children.Add(remove);
            controls.Children.Add(follows);
            showScreens += () =>
            {
                var state = Core.State;
                var screen = state.Screens.First(one => one.Key == key);
                var input = SetupWords.InputOf(screen);
                detail.Text = screen.IsTv ? T("LG TV", "LG 电视") + " · " + input
                    : T("Monitor", "显示器") + " · " + input + " · " + T("experimental", "实验功能");
                link.Text = pairing ? T("Pairing…", "正在配对…") : state.TvReachable.HasValue
                    ? Connection(state.TvReachable.Value) : T("Connecting…", "正在连接…");
                pair.Visibility = link.Visibility = screen.IsTv && screen.Enabled ? Visibility.Visible : Visibility.Collapsed;
                // The core owns the switch, also after an error.
                showing = true;
                follows.IsChecked = screen.Enabled;
                showing = false;
            };
            return Line(labels, controls);
        }

        async void Change(Func<ScreenInfo, Task> change, string key)
        {
            var screen = Core.State.Screens.FirstOrDefault(one => one.Key == key);
            if (changing || screen == null) return;
            changing = true;
            var focused = Keyboard.FocusedElement as UIElement;
            screens.IsEnabled = false;
            try { await change(screen); }
            catch (Exception e) { Notice.Show(e.Message); }
            finally { changing = false; Status(); }
            // The keyboard lost its place while the rows were off.
            if (IsActive && focused != null && focused.IsVisible) focused.Focus();
        }

        static string UpdateWords(State state)
        {
            var name = state.Update as string;
            string detail = null;
            if (state.Update is Dictionary<string, object> known) (name, detail) = (known.Keys.First(), (string)known.Values.First());
            switch (name)
            {
                case "Looking": return state.Version + T(", looking for a new one", "，正在检查");
                case "Newest": return state.Version + T(", the newest", "，已是最新");
                case "Waiting": return detail + T(" is ready and waits until you are done", " 已就绪，等你用完就安装");
                case "Installing": return T("Installing ", "正在安装 ") + detail;
                case "Failed": return detail;
                default: return state.Version;
            }
        }

        async void LookForUpdate()
        {
            try { await Core.Update(); }
            catch (Exception e) { Notice.Show(e.Message); }
        }

        static string Connection(bool connected) => connected ? T("Connected", "已连接") : T("Not connected", "未连接");

        void Enabled() => appearance.IsEnabled = clipboard.IsEnabled = updates.IsEnabled = !clearing && Core.Problem == null;

        async void Save(Action<Preferences> edit)
        {
            var next = (Preferences)preferences.Clone();
            edit(next);
            if (next.Limit == preferences.Limit && Opaque(next) == Opaque(preferences) &&
                next.Language == preferences.Language && next.SkipsPrivate == preferences.SkipsPrivate &&
                next.ClearsAtLogin == preferences.ClearsAtLogin && next.Updates == preferences.Updates) return;
            preferences = next;
            // The controls stay on meanwhile, or the keyboard would lose its place.
            if (saving) return;
            saving = true;
            var language = kept.Language;
            try
            {
                while (kept != preferences)
                {
                    var wanted = preferences;
                    await Core.Prefer(wanted);
                    kept = wanted;
                }
                if (language != kept.Language) { Words.Speak(kept.Language); Build(); }
            }
            catch (Exception e) { preferences = kept; Build(); Notice.Show(e.Message); }
            finally { saving = false; }
        }

        async void Clear()
        {
            if (MessageBox.Show(this, T("Clear all clipboard items except pinned items?", "清除剪贴板历史中所有未固定的项目？"),
                Title, MessageBoxButton.YesNo, MessageBoxImage.Warning, MessageBoxResult.No) != MessageBoxResult.Yes) return;
            clearing = true;
            Enabled();
            try { await Panel.ClearBoth(); }
            catch (Exception e) { Notice.Show(e.Message); }
            finally { clearing = false; Enabled(); }
        }

        async void Pair()
        {
            if (pairing) return;
            pairing = true;
            Status();
            try { await Core.Pair(); }
            catch (Exception e) { Notice.Show(e.Message); }
            finally { pairing = false; Status(); }
        }

        void SetLogin(bool start)
        {
            try { WindowsInstall.StartAtLogin(start, WindowsInstall.Executable); }
            catch (Exception e) { Build(); Notice.Show(e.Message); }
        }

        static void OpenFolder()
        {
            try
            {
                Directory.CreateDirectory(WindowsInstall.SettingsFolder);
                Process.Start(new ProcessStartInfo(WindowsInstall.SettingsFolder) { UseShellExecute = true })?.Dispose();
            }
            catch (Exception e) { Notice.Show(e.Message); }
        }

        /// Shown the other way round than it is kept: 100% is solid.
        static int Opaque(Preferences p) => (int)Math.Round((1 - p.Transparency) * 100);

        void Preview(int value)
        {
            sampleTint.Opacity = value / 100.0;
            tint?.Invoke(1 - value / 100.0);
        }

        Border PreviewPanel()
        {
            var layers = new Grid();
            sampleTint = new Border { Background = Look.Paper, CornerRadius = new CornerRadius(12) };
            layers.Children.Add(sampleTint);
            var label = Look.Text(T("Clipboard panel preview", "剪贴板面板预览"), 13);
            label.Margin = new Thickness(12, 0, 0, 0);
            layers.Children.Add(label);
            return new Border
            {
                Background = new LinearGradientBrush(Color.FromRgb(0x73, 0x89, 0xa0), Color.FromRgb(0xb6, 0x92, 0x7f), 20),
                Child = layers, CornerRadius = new CornerRadius(12), Height = 33, Margin = new Thickness(0, 1, 0, 4),
            };
        }

        StackPanel Section(string title)
        {
            var heading = Look.Text(title, 13, 0.75);
            heading.FontWeight = FontWeights.SemiBold;
            heading.Margin = new Thickness(3, 0, 0, 5);
            var group = new StackPanel { Margin = new Thickness(0, 0, 0, 10) };
            var rows = new StackPanel();
            group.Children.Add(heading);
            group.Children.Add(new Border { Background = Look.Card, CornerRadius = new CornerRadius(14), Padding = new Thickness(14, 4, 14, 4), Child = rows });
            cards.Children.Add(group);
            return rows;
        }

        FrameworkElement OtherComputer()
        {
            var labels = new StackPanel();
            labels.Children.Add(Look.Text(T("Other computer", "另一台电脑")));
            labels.Children.Add(linkState);
            return labels;
        }

        static Grid Line(string name, FrameworkElement control, string hint = null)
        {
            var labels = new StackPanel();
            if (name != null) labels.Children.Add(Look.Text(name));
            if (hint != null)
            {
                var detail = Look.Text(hint, 12, 0.75);
                detail.TextWrapping = TextWrapping.Wrap;
                labels.Children.Add(detail);
            }
            return Line(labels, control);
        }

        static Grid Line(FrameworkElement label, FrameworkElement control)
        {
            var row = new Grid { Margin = new Thickness(0, 4, 0, 4), MinHeight = 26 };
            row.ColumnDefinitions.Add(new ColumnDefinition());
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            label.VerticalAlignment = control.VerticalAlignment = VerticalAlignment.Center;
            label.Margin = new Thickness(0, 0, 12, 0);
            Grid.SetColumn(control, 1);
            row.Children.Add(label);
            row.Children.Add(control);
            return row;
        }

        static CheckBox Check(string name, bool value, Action<bool> change)
        {
            var check = new CheckBox
            {
                IsChecked = value, Background = Look.Ink(0.22), BorderBrush = Look.Ink(),
                Foreground = Look.Paper, Template = checkLook,
            };
            AutomationProperties.SetName(check, name);
            Spring knob = null;
            void Slide(bool jump)
            {
                if (!(check.Template.FindName("Knob", check) is FrameworkElement part)) return;
                if (knob == null) { knob = new Spring(0, 0.28, 0.3, v => part.RenderTransform = new TranslateTransform(v, 0)); jump = true; }
                var to = check.IsChecked == true ? 18 : 0;
                if (jump) knob.Jump(to); else knob.To(to);
            }
            check.Loaded += (s, e) => Slide(true);
            check.LayoutUpdated += (s, e) => { if (knob == null) Slide(true); };
            check.Checked += (s, e) => { Slide(false); change(true); };
            check.Unchecked += (s, e) => { Slide(false); change(false); };
            return check;
        }

        static Button Button(string name, Action click)
        {
            var button = Look.Capsule(name, click);
            button.Focusable = true;
            AutomationProperties.SetName(button, name);
            return button;
        }

        static StackPanel Range(string name, string unit, int low, int high, int step, int value,
            Action<int> save, Action<int> preview = null, Action showPreview = null)
        {
            var slider = new Slider
            {
                Minimum = low, Maximum = high, TickFrequency = step, SmallChange = step, LargeChange = step * 5,
                IsSnapToTickEnabled = true, IsMoveToPointEnabled = true, Value = value, Width = 130,
                Foreground = Look.Ink(), Background = Look.Ink(0.22), Template = sliderLook,
                VerticalAlignment = VerticalAlignment.Center,
            };
            var field = new TextBox
            {
                Width = 46, FontSize = 14, MaxLength = 8, Padding = new Thickness(5, 6, 5, 6), TextAlignment = TextAlignment.Right,
                Text = value.ToString(CultureInfo.InvariantCulture), Background = Look.Paper, Foreground = Look.Ink(),
                CaretBrush = Look.Ink(), BorderBrush = Look.Ink(0.22), Margin = new Thickness(8, 0, 4, 0), Template = fieldLook,
            };
            AutomationProperties.SetName(slider, name);
            AutomationProperties.SetName(field, name + " (" + unit + ")");
            slider.PreviewMouseLeftButtonDown += (s, e) => showPreview?.Invoke();
            slider.PreviewKeyDown += (s, e) => showPreview?.Invoke();
            field.GotKeyboardFocus += (s, e) => showPreview?.Invoke();
            slider.ValueChanged += (s, e) =>
            {
                field.Text = ((int)slider.Value).ToString(CultureInfo.InvariantCulture);
                preview?.Invoke((int)slider.Value);
            };
            slider.AddHandler(MouseLeftButtonUpEvent, new MouseButtonEventHandler((s, e) => save((int)slider.Value)), true);
            slider.AddHandler(KeyUpEvent, new KeyEventHandler((s, e) =>
            {
                if (e.Key == Key.Left || e.Key == Key.Right || e.Key == Key.Up || e.Key == Key.Down ||
                    e.Key == Key.Home || e.Key == Key.End || e.Key == Key.PageUp || e.Key == Key.PageDown) save((int)slider.Value);
            }), true);
            field.PreviewKeyDown += (s, e) =>
            {
                if (e.Key != Key.Enter) return;
                if (int.TryParse(field.Text.Normalize(System.Text.NormalizationForm.FormKC), NumberStyles.Integer, CultureInfo.InvariantCulture, out var typed))
                {
                    var bounded = Math.Max(low, Math.Min(high, typed));
                    slider.Value = low + step * (int)Math.Round((bounded - low) / (double)step, MidpointRounding.AwayFromZero);
                    save((int)slider.Value);
                }
                field.Text = ((int)slider.Value).ToString(CultureInfo.InvariantCulture);
                e.Handled = true;
            };
            field.LostKeyboardFocus += (s, e) => field.Text = ((int)slider.Value).ToString(CultureInfo.InvariantCulture);
            var row = new StackPanel { Orientation = Orientation.Horizontal };
            row.Children.Add(slider);
            row.Children.Add(field);
            row.Children.Add(Look.Text(unit, 12, 0.72));
            return row;
        }

        static readonly ControlTemplate fieldLook = (ControlTemplate)Look.Parse(@"
<ControlTemplate TargetType='TextBox'>
  <Border CornerRadius='9' Background='{TemplateBinding Background}' BorderBrush='{TemplateBinding BorderBrush}' BorderThickness='1'>
    <ScrollViewer x:Name='PART_ContentHost'/>
  </Border>
</ControlTemplate>");

        /// The bar lies over the content, which so keeps its width.
        static readonly ControlTemplate scrollLook = (ControlTemplate)Look.Parse(@"
<ControlTemplate TargetType='ScrollViewer'>
  <Grid>
    <ScrollContentPresenter/>
    <ScrollBar x:Name='PART_VerticalScrollBar' HorizontalAlignment='Right' Width='14' MinWidth='0' Foreground='{TemplateBinding Foreground}'
        Maximum='{TemplateBinding ScrollableHeight}' ViewportSize='{TemplateBinding ViewportHeight}'
        Value='{Binding VerticalOffset, Mode=OneWay, RelativeSource={RelativeSource TemplatedParent}}' Visibility='{TemplateBinding ComputedVerticalScrollBarVisibility}'>
      <ScrollBar.Template><ControlTemplate TargetType='ScrollBar'>
        <Grid Background='Transparent'>
          <Track x:Name='PART_Track' IsDirectionReversed='True' Margin='0,6'>
            <Track.DecreaseRepeatButton><RepeatButton Command='ScrollBar.PageUpCommand' Opacity='0' Focusable='False'/></Track.DecreaseRepeatButton>
            <Track.IncreaseRepeatButton><RepeatButton Command='ScrollBar.PageDownCommand' Opacity='0' Focusable='False'/></Track.IncreaseRepeatButton>
            <Track.Thumb><Thumb><Thumb.Template><ControlTemplate TargetType='Thumb'>
              <Border Background='Transparent'>
                <Border x:Name='Pill' Width='5' CornerRadius='2.5' Opacity='0.35' Background='{Binding Foreground, RelativeSource={RelativeSource AncestorType=ScrollBar}}'/>
              </Border>
              <ControlTemplate.Triggers><Trigger Property='IsMouseOver' Value='True'><Setter TargetName='Pill' Property='Opacity' Value='0.6'/></Trigger></ControlTemplate.Triggers>
            </ControlTemplate></Thumb.Template></Thumb></Track.Thumb>
          </Track>
        </Grid>
      </ControlTemplate></ScrollBar.Template>
    </ScrollBar>
  </Grid>
</ControlTemplate>");

        static readonly ControlTemplate sliderLook = (ControlTemplate)Look.Parse(@"
<ControlTemplate TargetType='Slider'>
  <Grid Height='24' Background='Transparent'>
    <Border Height='4' CornerRadius='2' Background='{TemplateBinding Background}' Margin='7,0'/>
    <Track x:Name='PART_Track'>
      <Track.Thumb>
        <Thumb Width='15' Height='20' Focusable='False'>
          <Thumb.Template><ControlTemplate TargetType='Thumb'>
            <Border Width='15' Height='15' CornerRadius='8' Background='{Binding Foreground, RelativeSource={RelativeSource AncestorType=Slider}}'/>
          </ControlTemplate></Thumb.Template>
        </Thumb>
      </Track.Thumb>
    </Track>
  </Grid>
</ControlTemplate>");

        static readonly ControlTemplate checkLook = (ControlTemplate)Look.Parse(@"
<ControlTemplate TargetType='CheckBox'>
  <Border x:Name='Box' Width='40' Height='22' CornerRadius='11' Background='{TemplateBinding Background}' Padding='3'>
    <Ellipse x:Name='Knob' Width='16' HorizontalAlignment='Left' Fill='{TemplateBinding BorderBrush}'><Ellipse.RenderTransform><TranslateTransform/></Ellipse.RenderTransform></Ellipse>
  </Border>
  <ControlTemplate.Triggers>
    <Trigger Property='IsChecked' Value='True'>
      <Setter TargetName='Box' Property='Background' Value='{Binding BorderBrush, RelativeSource={RelativeSource TemplatedParent}}'/>
      <Setter TargetName='Knob' Property='Fill' Value='{Binding Foreground, RelativeSource={RelativeSource TemplatedParent}}'/>
    </Trigger>
    <Trigger Property='IsEnabled' Value='False'><Setter TargetName='Box' Property='Opacity' Value='0.5'/></Trigger>
  </ControlTemplate.Triggers>
</ControlTemplate>");
    }
}
