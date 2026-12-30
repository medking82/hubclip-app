using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Media.Imaging;
using System.Windows.Threading;

namespace HubClip
{
    /// The clipboard history, over whatever the user is doing.
    sealed class Panel : Window
    {
        /// Room around the panel for its shadow and for the spring to overshoot.
        const double Edge = 24;

        public Action Settings = () => { };

        Size panel;
        readonly Border face, tint, halo;
        readonly ImageBrush behind = new ImageBrush { ViewboxUnits = BrushMappingMode.Absolute, Stretch = Stretch.Fill };
        readonly TextBox search;
        readonly TextBlock hint, empty, status, action;
        bool clear;
        readonly HubIcon hub = new HubIcon();
        readonly Button act, gear, wipe;
        readonly TextBlock wipeName;
        readonly Border actBack;
        readonly StackPanel list = new StackPanel();
        readonly Border focusMark;
        readonly ScrollViewer scroll;
        readonly Dictionary<Kind?, Button> filters = new Dictionary<Kind?, Button>();
        readonly Border filterMark;
        readonly Spring size, focusY, focusHeight, filterX, filterWidth, scrollY;
        readonly Dictionary<string, Row> rows = new Dictionary<string, Row>();
        /// In the order they were chosen.
        readonly List<string> picked = new List<string>();

        List<Clip> shown = new List<Clip>();
        Kind? filter;
        string focus;
        IntPtr before;
        Native.Box screen;
        bool open;
        int? previewStyle;

        public Panel()
        {
            Title = "HubClip";
            WindowStyle = WindowStyle.None;
            AllowsTransparency = true;
            Background = Brushes.Transparent;
            ShowInTaskbar = false;
            ResizeMode = ResizeMode.NoResize;
            Topmost = true;
            FontFamily = Look.Font;
            UseLayoutRounding = true;
            TextOptions.SetTextFormattingMode(this, TextFormattingMode.Ideal);

            search = new TextBox
            {
                FontSize = 18,
                Background = Brushes.Transparent,
                BorderThickness = new Thickness(0),
                Foreground = Look.Ink(),
                CaretBrush = Look.Ink(),
                VerticalContentAlignment = VerticalAlignment.Center,
            };
            hint = Look.Text("", 18, 0.55);
            hint.IsHitTestVisible = false;
            hint.Margin = new Thickness(3, 0, 0, 1);
            var glyph = Look.Text("\uE713", 16);
            glyph.FontFamily = Look.Icons;
            glyph.HorizontalAlignment = HorizontalAlignment.Center;
            gear = Look.Springy(new Border { Width = 36, Height = 36, CornerRadius = new CornerRadius(18), Background = Brushes.Transparent, Child = glyph }, () => { Hide(false); Settings(); });
            var top = new Grid { Margin = new Thickness(10, 0, 0, 0) };
            top.ColumnDefinitions.Add(new ColumnDefinition());
            top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            top.Children.Add(search);
            top.Children.Add(hint);
            Grid.SetColumn(gear, 1);
            top.Children.Add(gear);

            filterMark = Mark(new CornerRadius(14), 0.13);
            filterMark.VerticalAlignment = VerticalAlignment.Stretch;
            var names = new StackPanel { Orientation = Orientation.Horizontal };
            foreach (var kind in new Kind?[] { null, Kind.Text, Kind.Image, Kind.Link })
            {
                var button = Look.Springy(new Border { Padding = new Thickness(12, 5, 12, 6), Background = Brushes.Transparent, Child = Look.Text("", 13) }, () => Choose(kind));
                button.Margin = new Thickness(0, 0, 2, 0);
                filters[kind ?? (Kind)(-1)] = button;
                names.Children.Add(button);
            }
            var middle = new Grid { Margin = new Thickness(0, 6, 0, 6), HorizontalAlignment = HorizontalAlignment.Left };
            middle.Children.Add(filterMark);
            middle.Children.Add(names);
            var bin = Look.Text("\uE74D", 13, 0.75);
            bin.FontFamily = Look.Icons;
            bin.Margin = new Thickness(0, 0, 6, 0);
            wipeName = Look.Text("", 13, 0.75);
            var wiping = new StackPanel { Orientation = Orientation.Horizontal };
            wiping.Children.Add(bin);
            wiping.Children.Add(wipeName);
            wipe = Look.Springy(new Border { Padding = new Thickness(12, 5, 12, 6), Background = Brushes.Transparent, Child = wiping }, () => Try(ClearBoth()));
            wipe.HorizontalAlignment = HorizontalAlignment.Right;
            wipe.VerticalAlignment = VerticalAlignment.Center;
            var line = new Grid();
            line.Children.Add(middle);
            line.Children.Add(wipe);
            var (fx, fw) = Move(filterMark, false);
            filterX = new Spring(0, 0.25, 0.25, fx);
            filterWidth = new Spring(0, 0.25, 0.25, fw);

            focusMark = Mark(new CornerRadius(16), 0.1);
            var (my, mh) = Move(focusMark, true);
            focusY = new Spring(0, 0.25, 0.25, my);
            focusHeight = new Spring(0, 0.25, 0.25, mh);
            var stack = new Grid { VerticalAlignment = VerticalAlignment.Top };
            stack.Children.Add(focusMark);
            stack.Children.Add(list);
            scroll = new ScrollViewer
            {
                Content = stack,
                VerticalScrollBarVisibility = ScrollBarVisibility.Hidden,
                HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
                Focusable = false,
                PanningMode = PanningMode.VerticalOnly,
            };
            scrollY = new Spring(0, 0.3, 0, v => scroll.ScrollToVerticalOffset(v));
            scroll.PreviewMouseWheel += Wheel;
            scroll.ScrollChanged += (s, e) => { LoadPictures(); };
            stack.SizeChanged += (s, e) => { PlaceFocus(false); LoadPictures(); };
            empty = Look.Text("", 14);
            empty.TextWrapping = TextWrapping.Wrap;
            empty.TextAlignment = TextAlignment.Center;
            empty.HorizontalAlignment = HorizontalAlignment.Center;
            empty.Margin = new Thickness(32);
            var body = new Grid();
            body.Children.Add(scroll);
            body.Children.Add(empty);
            Round(body, 16);

            status = Look.Text("", 13);
            status.Margin = new Thickness(10, 0, 10, 0);
            action = Look.Text("", 13);
            action.FontWeight = FontWeights.Medium;
            actBack = new Border { CornerRadius = new CornerRadius(17), Padding = new Thickness(16, 0, 16, 1), Height = 34, Child = action };
            act = Look.Springy(actBack, Act);
            var foot = new DockPanel { Margin = new Thickness(12, 10, 0, 0) };
            DockPanel.SetDock(act, Dock.Right);
            foot.Children.Add(act);
            foot.Children.Add(hub);
            foot.Children.Add(status);

            var all = new Grid { Margin = new Thickness(12) };
            foreach (var height in new[] { GridLength.Auto, GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto })
                all.RowDefinitions.Add(new RowDefinition { Height = height });
            var at = 0;
            foreach (var part in new FrameworkElement[] { top, line, body, foot })
            {
                Grid.SetRow(part, at++);
                all.Children.Add(part);
            }
            halo = new Border { Child = all };

            tint = new Border { Background = Look.Paper, CornerRadius = new CornerRadius(28) };
            face = new Border { CornerRadius = new CornerRadius(28), Background = Look.Paper };
            var layers = new Grid();
            layers.Children.Add(new Border
            {
                CornerRadius = new CornerRadius(28),
                Background = Look.Paper,
                Effect = new DropShadowEffect { BlurRadius = 24, ShadowDepth = 5, Direction = 270, Opacity = 0.32 },
                CacheMode = new BitmapCache(),
            });
            layers.Children.Add(face);
            layers.Children.Add(tint);
            layers.Children.Add(new Border { CornerRadius = new CornerRadius(28), BorderBrush = Look.Ink(0.12), BorderThickness = new Thickness(1) });
            layers.Children.Add(halo);
            layers.Margin = new Thickness(Edge);
            var scale = new ScaleTransform(1, 1);
            layers.RenderTransform = scale;
            layers.RenderTransformOrigin = new Point(0.5, 0.5);
            Resize(new Size(400, 560));
            size = new Spring(0, 0.28, 0.28, v =>
            {
                scale.ScaleX = scale.ScaleY = 0.9 + 0.1 * v;
                Opacity = Math.Max(0, Math.Min(1, v * 1.6));
                if (!open && v < 0.05) Gone();
            });
            Content = layers;

            layers.MouseLeftButtonDown += (s, e) => { if (e.ButtonState == MouseButtonState.Pressed) DragMove(); };
            LocationChanged += (s, e) => AlignBehind();
            search.TextChanged += (s, e) =>
            {
                hint.Visibility = search.Text.Length == 0 ? Visibility.Visible : Visibility.Collapsed;
                Fill(true);
            };
            // While Chinese is being typed the box is empty but not blank.
            TextCompositionManager.AddPreviewTextInputStartHandler(search, (s, e) => hint.Visibility = Visibility.Collapsed);
            PreviewKeyDown += Press;
            Deactivated += (s, e) => Hide(true);
            Look.Changed += () => { hub.InvalidateVisual(); ShowAction(); };
            Core.Updated += Refresh;
            Speak();
        }

        /// The words that do not change while the panel is open.
        public void Speak()
        {
            hint.Text = Words.T("Search", "搜索");
            AutomationProperties.SetName(search, hint.Text);
            AutomationProperties.SetName(gear, Words.T("Settings", "设置"));
            wipeName.Text = Words.T("Clear", "清空");
            wipe.ToolTip = Words.T("Clears the history and the clipboard, on the other computer too. Pinned items stay.", "清空历史和当前剪贴板，另一台也一起清。固定的会保留。");
            AutomationProperties.SetName(wipe, wipeName.Text);
            foreach (var f in filters)
            {
                var name = f.Key == Kind.Text ? Words.T("Text", "文字") : f.Key == Kind.Image ? Words.T("Images", "图片")
                    : f.Key == Kind.Link ? Words.T("Links", "链接") : Words.T("All", "全部");
                ((TextBlock)((Border)f.Value.Content).Child).Text = name;
                AutomationProperties.SetName(f.Value, name);
            }
            rows.Clear();
            Refresh();
        }

        static Border Mark(CornerRadius corners, double alpha) => new Border
        {
            CornerRadius = corners,
            Background = Look.Ink(alpha),
            HorizontalAlignment = HorizontalAlignment.Left,
            VerticalAlignment = VerticalAlignment.Top,
            Visibility = Visibility.Collapsed,
        };

        /// How to move and stretch a mark, down the list or along a line.
        static (Action<double>, Action<double>) Move(Border mark, bool down)
        {
            var shift = new TranslateTransform();
            mark.RenderTransform = shift;
            if (!down) return (v => shift.X = v, v => mark.Width = Math.Max(0, v));
            mark.HorizontalAlignment = HorizontalAlignment.Stretch;
            return (v => shift.Y = v, v => mark.Height = Math.Max(0, v));
        }

        static void Round(FrameworkElement part, double radius)
        {
            part.SizeChanged += (s, e) => part.Clip = new RectangleGeometry(new Rect(e.NewSize), radius, radius);
        }

        /// Before Windows' scaling, without the room for the shadow.
        void Resize(Size to)
        {
            panel = to;
            Width = to.Width + 2 * Edge;
            Height = to.Height + 2 * Edge;
            foreach (var row in rows.Values) row.Tall(to.Height / 4);
        }

        // Opening and closing

        protected override void OnSourceInitialized(EventArgs e)
        {
            base.OnSourceInitialized(e);
            Native.HideFromSwitcher(new WindowInteropHelper(this).Handle);
        }

        /// Alt+F4 only puts it away: a closed window could not be shown again.
        protected override void OnClosing(System.ComponentModel.CancelEventArgs e)
        {
            e.Cancel = true;
            StopPreview();
            Hide(true);
        }

        /// `corner` puts it by the taskbar's icons, for a click on ours.
        public void Toggle(bool corner)
        {
            StopPreview();
            if (open) Hide(true); else Open(corner);
        }

        /// For starting HubClip while it runs, however often.
        public void Reveal()
        {
            StopPreview();
            if (open) Native.SetForegroundWindow(new WindowInteropHelper(this).Handle);
            else Open(false);
        }

        public void Preview(Window settings, bool show)
        {
            if (!show) { StopPreview(); return; }
            if (open || !settings.IsActive) return;
            var settingsHandle = new WindowInteropHelper(settings).Handle;
            if (!Native.GetWindowRect(settingsHandle, out var box)) return;
            var (all, work, scale) = Native.Screen(new Native.Dot { X = box.Left + box.Width / 2, Y = box.Top + box.Height / 2 });
            Rect Logical(Native.Box b) => new Rect(b.Left / scale, b.Top / scale, b.Width / scale, b.Height / scale);
            var area = Logical(work);
            Resize(Fit.Panel(area.Size));
            var at = Fit.Beside(Logical(box), panel, area);
            int x = (int)((at.X - Edge) * scale), y = (int)((at.Y - Edge) * scale), w = (int)(Width * scale), h = (int)(Height * scale);

            if (IsVisible) { size.Jump(0); Gone(); }
            var window = new WindowInteropHelper(this).EnsureHandle();
            previewStyle = Native.PassThrough(window);
            ShowActivated = false;
            Topmost = false;
            screen = all;
            behind.ImageSource = SystemParameters.HighContrast ? null : Native.Blurred(all);
            open = true;
            (search.Text, filter, focus) = ("", null, null);
            picked.Clear();
            Refresh();
            Tint(Core.State.Preferences.Transparency);
            for (var i = 0; i < 2; i++) Native.SetWindowPos(window, IntPtr.Zero, x, y, w, h, 0x0014);
            size.Jump(1);
            Show();
            // Behind the settings, so that neither it nor its shadow covers them.
            Native.SetWindowPos(window, settingsHandle, 0, 0, 0, 0, 0x0013);
            AlignBehind();
            scroll.ScrollToTop();
            UpdateLayout();
            Settle();
        }

        void StopPreview()
        {
            if (!previewStyle.HasValue) return;
            Hide(false);
            Native.RestoreStyle(new WindowInteropHelper(this).Handle, previewStyle.Value);
            previewStyle = null;
            ShowActivated = true;
            Topmost = true;
        }

        void Open(bool corner)
        {
            before = Native.GetForegroundWindow();
            Native.GetCursorPos(out var at);
            var (all, work, scale) = Native.Screen(at);
            screen = all;
            Resize(Fit.Panel(new Size(work.Width / scale, work.Height / scale)));
            // A panel still fading out must not appear behind itself.
            if (IsVisible) { size.Jump(0); base.Hide(); }
            behind.ImageSource = SystemParameters.HighContrast ? null : Native.Blurred(all);
            open = true;
            (search.Text, filter, focus) = ("", null, null);
            picked.Clear();
            Refresh();
            Tint(Core.State.Preferences.Transparency);

            var window = new WindowInteropHelper(this).EnsureHandle();
            int w = (int)(Width * scale), h = (int)(Height * scale), margin = (int)((Edge - 12) * scale);
            var x = corner ? work.Right - w + margin : work.Left + (work.Width - w) / 2;
            var y = corner ? work.Bottom - h + margin : work.Top + (work.Height - h) / 2;
            ((FrameworkElement)Content).RenderTransformOrigin = corner ? new Point(0.8, 1) : new Point(0.5, 0.5);
            // Twice: arriving on a screen with another scale resizes the window.
            for (var i = 0; i < 2; i++) Native.SetWindowPos(window, IntPtr.Zero, x, y, w, h, 0x0014);
            size.Jump(0);
            Show();
            Activate();
            Native.SetForegroundWindow(window);
            search.Focus();
            AlignBehind();
            scroll.ScrollToTop();
            UpdateLayout();
            PlaceFocus(false);
            PlaceFilter(false);
            size.To(1);
        }

        void Hide(bool animated)
        {
            if (!open) return;
            open = false;
            if (animated) size.To(0); else size.Jump(0);
        }

        void Gone()
        {
            if (!IsVisible) return;
            base.Hide();
            behind.ImageSource = null;
            foreach (var row in rows.Values) row.Forget();
        }

        /// Shows the part of the blurred screen that the panel covers.
        void AlignBehind()
        {
            if (behind.ImageSource == null) return;
            var window = new WindowInteropHelper(this).Handle;
            if (window == IntPtr.Zero || !Native.GetWindowRect(window, out var box)) return;
            var scale = box.Width / Width;
            behind.Viewbox = new Rect(
                (box.Left + Edge * scale - screen.Left) / Native.Shrunk,
                (box.Top + Edge * scale - screen.Top) / Native.Shrunk,
                panel.Width * scale / Native.Shrunk,
                panel.Height * scale / Native.Shrunk);
        }

        /// 0 is solid, 1 has no tint.
        public void Tint(double transparency)
        {
            var glass = behind.ImageSource != null;
            face.Background = glass ? (Brush)behind : Look.Paper;
            tint.Opacity = glass ? 1 - transparency : 1;
            // With little tint, a glow in its colour and stronger greys keep text readable.
            clear = glass && transparency > 0.4;
            hint.Foreground = Look.Ink(clear ? 0.85 : 0.55);
            foreach (var row in rows.Values) row.Stand(clear);
            halo.Effect = clear
                ? new DropShadowEffect { ShadowDepth = 0, BlurRadius = 5, Color = Look.Paper.Color, Opacity = Math.Min(1, transparency) }
                : null;
        }

        // What it shows

        void Refresh()
        {
            var state = Core.State;
            hub.Side = state.Side;
            hub.Visibility = state.Follows ? Visibility.Visible : Visibility.Collapsed;
            status.Text = Status(state);
            status.ToolTip = Core.Problem;
            if (open) Fill(false);
        }

        static string Status(State s)
        {
            if (Core.Problem != null) return Core.Problem;
            if (s.Follows)
            {
                if (s.Tv && s.TvReachable == false) return Words.T("TV not reachable", "连不上电视");
                switch (s.Side)
                {
                    case "Here": return Words.T("Keyboard and mouse are here", "键鼠在这台");
                    case "Away": return Words.T("Keyboard and mouse are on the other computer", "键鼠在另一台");
                    case "Absent": return Words.T("Hub is not connected", "没找到 Hub");
                    default: return Words.T("Looking for the hub", "正在查找 Hub");
                }
            }
            if (s.Linked == null) return "";
            return s.Linked == true ? Words.T("Linked to the other computer", "已连上另一台") : Words.T("Other computer not reachable", "连不上另一台");
        }

        void Fill(bool anew)
        {
            var state = Core.State;
            var query = search.Text.Trim();
            shown = state.Clips.Where(c => (filter == null || c.Kind == filter) && c.Matches(query)).ToList();
            picked.RemoveAll(id => state.Clips.All(c => c.Id != id));
            foreach (var id in rows.Keys.Except(state.Clips.Select(c => c.Id)).ToList()) rows.Remove(id);
            var wanted = shown.Select(c =>
            {
                if (!rows.TryGetValue(c.Id, out var row)) rows[c.Id] = row = NewRow(c);
                row.Update(c, state, picked.IndexOf(c.Id) + 1);
                return row;
            }).ToList();
            if (!list.Children.Cast<Row>().SequenceEqual(wanted))
            {
                list.Children.Clear();
                foreach (var row in wanted) list.Children.Add(row);
            }
            if (anew || shown.All(c => c.Id != focus)) focus = shown.FirstOrDefault()?.Id;
            if (anew) { scrollY.Jump(0); scroll.ScrollToTop(); }
            empty.Text = shown.Count > 0 ? "" : query.Length > 0 || filter != null
                ? Words.T("Nothing found. Try another word.", "没有找到，换个词试试。")
                : Words.T("Copy something and it appears here.", "复制点什么，就会出现在这里。");
            foreach (var f in filters)
                ((TextBlock)((Border)f.Value.Content).Child).FontWeight = f.Key == (filter ?? (Kind)(-1)) ? FontWeights.SemiBold : FontWeights.Normal;
            ShowAction();
            Dispatcher.BeginInvoke(DispatcherPriority.Loaded, new Action(() => { PlaceFocus(true); PlaceFilter(true); LoadPictures(); }));
        }

        Row NewRow(Clip clip)
        {
            var row = new Row(clip);
            // A double click pastes; a single one chooses.
            row.PreviewMouseDoubleClick += (s, e) =>
            {
                if (e.ChangedButton != MouseButton.Left) return;
                e.Handled = true;
                Paste(new[] { row.Clip });
            };
            row.Click += (s, e) => Pick(row.Clip);
            row.Stand(clear);
            row.Tall(panel.Height / 4);
            // Not when the list moves under a pointer at rest.
            row.MouseMove += (s, e) =>
            {
                var at = e.GetPosition(this);
                if (at == pointer) return;
                pointer = at;
                if (focus != row.Clip.Id) { focus = row.Clip.Id; PlaceFocus(true); }
            };
            row.ContextMenuOpening += (s, e) => row.ContextMenu = Menu(row.Clip);
            row.ContextMenu = new ContextMenu();
            return row;
        }

        Point pointer;

        ContextMenu Menu(Clip clip)
        {
            var menu = Menus.New();
            menu.Items.Add(Menus.Item(Words.T("Paste", "粘贴"), () => Paste(new[] { clip }), "\uE77F"));
            menu.Items.Add(Menus.Item(clip.Pinned ? Words.T("Unpin", "取消固定") : Words.T("Pin", "固定"), () => Try(Core.Pin(clip, !clip.Pinned)), clip.Pinned ? "\uE77A" : "\uE718"));
            menu.Items.Add(Menus.Item(Words.T("Delete", "删除"), () => Try(Core.Remove(clip)), "\uE74D"));
            return menu;
        }

        void Pick(Clip clip)
        {
            if (!picked.Remove(clip.Id)) picked.Add(clip.Id);
            focus = clip.Id;
            foreach (Row row in list.Children) row.Number(picked.IndexOf(row.Clip.Id) + 1);
            ShowAction();
            PlaceFocus(true);
        }

        void Choose(Kind? kind)
        {
            filter = kind;
            Fill(true);
        }

        void ShowAction()
        {
            var paste = picked.Count > 0 || !Core.State.Tv;
            action.Text = picked.Count > 1 ? Words.T($"Paste {picked.Count} in Order", $"依次粘贴 {picked.Count} 项")
                : paste ? Words.T("Paste", "粘贴") : Words.T("Show on TV", "电视切到这台");
            AutomationProperties.SetName(act, action.Text);
            actBack.Background = picked.Count > 0 ? Look.Ink() : Look.Ink(0.13);
            action.Foreground = picked.Count > 0 ? Look.Paper : Look.Ink();
        }

        void PlaceFocus(bool glide)
        {
            var row = list.Children.Cast<Row>().FirstOrDefault(r => r.Clip.Id == focus);
            var was = focusMark.Visibility == Visibility.Visible;
            focusMark.Visibility = row == null ? Visibility.Collapsed : Visibility.Visible;
            if (row == null || !row.IsArrangeValid || row.ActualHeight == 0) return;
            var y = row.TranslatePoint(new Point(), list).Y;
            To(focusY, y, glide && was);
            To(focusHeight, row.ActualHeight, glide && was);
        }

        void PlaceFilter(bool glide)
        {
            var button = filters[filter ?? (Kind)(-1)];
            if (button.ActualWidth == 0) return;
            var was = filterMark.Visibility == Visibility.Visible;
            filterMark.Visibility = Visibility.Visible;
            To(filterX, button.TranslatePoint(new Point(), (UIElement)button.Parent).X, glide && was);
            To(filterWidth, button.ActualWidth, glide && was);
        }

        static void To(Spring spring, double value, bool glide)
        {
            if (glide) spring.To(value); else spring.Jump(value);
        }

        void Wheel(object sender, MouseWheelEventArgs e)
        {
            e.Handled = true;
            Scroll(scrollTarget - e.Delta / 120.0 * 80);
        }

        double scrollTarget => scrolling ? scrollY.Target : scroll.VerticalOffset;
        bool scrolling => Math.Abs(scrollY.Target - scroll.VerticalOffset) < 2000 && scrollAt == scrollY.Target;
        double scrollAt = -1;

        void Scroll(double to)
        {
            to = Math.Max(0, Math.Min(scroll.ScrollableHeight, to));
            if (!scrolling) scrollY.Jump(scroll.VerticalOffset);
            scrollY.To(to);
            scrollAt = to;
        }

        /// Only pictures near the visible part are kept in memory.
        void LoadPictures()
        {
            if (!open) return;
            foreach (Row row in list.Children)
            {
                if (row.Clip.Kind != Kind.Image) continue;
                var y = row.TranslatePoint(new Point(), list).Y - scroll.VerticalOffset;
                if (y > -900 && y < scroll.ViewportHeight + 900) row.Load(Core.State.ImageFile(row.Clip));
                else row.Forget();
            }
        }

        // What it does

        void Press(object sender, KeyEventArgs e)
        {
            var ctrl = Keyboard.Modifiers == ModifierKeys.Control;
            var digit = e.Key >= Key.D1 && e.Key <= Key.D9 ? e.Key - Key.D1 : e.Key >= Key.NumPad1 && e.Key <= Key.NumPad9 ? e.Key - Key.NumPad1 : -1;
            // While an input method is at work the key is `ImeProcessed`.
            if (e.Key == Key.Escape) Leave();
            else if (e.Key == Key.Up) Step(-1);
            else if (e.Key == Key.Down) Step(1);
            else if (e.Key == Key.Enter) PasteChosen();
            else if (e.Key == Key.Delete && search.Text.Length == 0 && Focused != null) Try(Core.Remove(Focused));
            else if (ctrl && digit >= 0) { if (digit < shown.Count) Paste(new[] { shown[digit] }); }
            else return;
            e.Handled = true;
        }

        Clip Focused => shown.FirstOrDefault(c => c.Id == focus);

        /// Closes, and gives the keyboard back.
        void Leave()
        {
            Hide(true);
            Native.SetForegroundWindow(before);
        }

        void Step(int by)
        {
            if (shown.Count == 0) return;
            var at = shown.FindIndex(c => c.Id == focus);
            var to = Math.Max(0, Math.Min(shown.Count - 1, at + by));
            // The entry to delete is replaced by its neighbour, not the first.
            focus = shown[to].Id;
            PlaceFocus(true);
            var row = (Row)list.Children[to];
            var y = row.TranslatePoint(new Point(), list).Y;
            if (y < scrollTarget) Scroll(y);
            else if (y + row.ActualHeight > scrollTarget + scroll.ViewportHeight) Scroll(y + row.ActualHeight - scroll.ViewportHeight);
        }

        void Act()
        {
            if (picked.Count > 0 || !Core.State.Tv) { PasteChosen(); return; }
            act.IsEnabled = false;
            Try(Core.ShowOnTv(), () => act.IsEnabled = true);
        }

        /// At once, without a question: that is what the button is for.
        public static async Task ClearBoth()
        {
            await Core.Clear();
            if (Core.State.Linked == false)
                Notice.Show(Words.T("Cleared here. The other computer follows once it is connected.", "这台已清空，另一台连上后也会清空"));
        }

        async void Try(Task work, Action done = null)
        {
            try { await work; }
            catch (Exception e) { status.Text = e.Message; }
            done?.Invoke();
        }

        void PasteChosen()
        {
            var chosen = picked.Select(id => Core.State.Clips.FirstOrDefault(c => c.Id == id)).Where(c => c != null).ToList();
            if (chosen.Count == 0 && Focused != null) chosen.Add(Focused);
            Paste(chosen);
        }

        /// Never waits for an animation.
        async void Paste(IReadOnlyList<Clip> chosen)
        {
            if (chosen.Count == 0 || !open) return;
            var to = before;
            try
            {
                var copied = Core.Copy(chosen[0]);
                Hide(false);
                Native.SetForegroundWindow(to);
                await copied;
                // The keys go to whichever window is in front.
                for (var i = 0; i < 40 && Native.GetForegroundWindow() != to; i++) await Task.Delay(10);
                if (Native.GetForegroundWindow() != to || !Native.TakesKeys(to))
                {
                    Notice.Show(Words.T("Copied. Press Ctrl+V to paste.", "已复制，按 Ctrl+V 粘贴。"));
                    return;
                }
                for (var i = 0; i < chosen.Count; i++)
                {
                    if (i > 0)
                    {
                        // The other program reads the clipboard after the key press.
                        await Task.Delay(250);
                        await Core.Copy(chosen[i]);
                        // The rest must not land in a window that came up meanwhile.
                        if (Native.GetForegroundWindow() != to || !Native.TakesKeys(to))
                        {
                            Notice.Show(Words.T("Stopped: another window came to the front.", "已停止粘贴：别的窗口到了前面。"));
                            return;
                        }
                    }
                    Native.PressPaste();
                }
            }
            catch (Exception e) { Notice.Show(e.Message); }
        }

        /// For drawing it without a screen.
        public FrameworkElement Pose(ImageSource picture, Rect part, Size fit, string focused, params string[] chosen)
        {
            open = true;
            behind.ImageSource = picture;
            behind.Viewbox = part;
            Resize(fit);
            focus = focused;
            picked.Clear();
            picked.AddRange(chosen);
            Refresh();
            Tint(Core.State.Preferences.Transparency);
            size.Jump(1);
            return (FrameworkElement)Content;
        }

        public void Settle() { PlaceFocus(false); PlaceFilter(false); LoadPictures(); }
    }

    sealed class Row : Button
    {
        static readonly ControlTemplate bare = (ControlTemplate)Look.Parse("<ControlTemplate TargetType='Button'><ContentPresenter/></ControlTemplate>");

        public new Clip Clip { get; private set; }
        readonly Border back;
        readonly TextBlock pin, origin, number;
        readonly Border badge;
        readonly ImageBrush picture;
        readonly Border frame;
        readonly Spring pop, press;
        string loading;

        public Row(Clip clip)
        {
            Clip = clip;
            Template = bare;
            Focusable = false;
            Margin = new Thickness(0, 0, 0, 2);
            var title = Look.Text(clip.Title, 14);
            title.TextWrapping = TextWrapping.Wrap;
            title.MaxHeight = 40;
            title.VerticalAlignment = VerticalAlignment.Top;
            pin = Look.Text("\uE841", 11);
            pin.FontFamily = Look.Icons;
            pin.Margin = new Thickness(12, 0, 0, 0);
            origin = Look.Text("", 12, 0.75);
            origin.Margin = new Thickness(12, 0, 0, 0);
            number = Look.Text("", 12);
            number.Foreground = Look.Paper;
            number.FontWeight = FontWeights.SemiBold;
            number.HorizontalAlignment = HorizontalAlignment.Center;
            var scale = new ScaleTransform(0, 0);
            badge = new Border
            {
                CornerRadius = new CornerRadius(10), MinWidth = 20, Height = 20, Background = Look.Ink(), Child = number,
                Margin = new Thickness(12, 0, 0, 0), RenderTransform = scale, RenderTransformOrigin = new Point(0.5, 0.5), Visibility = Visibility.Collapsed,
            };
            pop = new Spring(0, 0.25, 0.35, v => scale.ScaleX = scale.ScaleY = Math.Max(0, v));

            var line = new DockPanel { LastChildFill = true };
            foreach (var part in new UIElement[] { badge, origin, pin })
            {
                DockPanel.SetDock(part, Dock.Right);
                line.Children.Add(part);
            }
            line.Children.Add(title);
            var all = new StackPanel { Margin = new Thickness(12, 10, 12, 11) };
            if (clip.Kind == Kind.Image)
            {
                picture = new ImageBrush { Stretch = Stretch.UniformToFill };
                frame = new Border { CornerRadius = new CornerRadius(10), Background = Look.Ink(0.06), Child = new Border { CornerRadius = new CornerRadius(10), Background = picture }, Margin = new Thickness(0, 1, 0, 9) };
                all.Children.Add(frame);
            }
            all.Children.Add(line);
            back = new Border { CornerRadius = new CornerRadius(16), Background = Brushes.Transparent, Child = all };
            Content = back;

            var give = new ScaleTransform(1, 1);
            RenderTransform = give;
            RenderTransformOrigin = new Point(0.5, 0.5);
            press = new Spring(1, 0.22, 0.4, v => give.ScaleX = give.ScaleY = v);
        }

        // A listener added from outside would keep every discarded row alive.
        protected override void OnIsPressedChanged(DependencyPropertyChangedEventArgs e)
        {
            base.OnIsPressedChanged(e);
            press?.To(IsPressed ? 0.975 : 1);
        }

        /// Whether the details must stand out from what is behind the panel.
        public void Stand(bool strong) => origin.Foreground = Look.Ink(strong ? 1 : 0.75);

        public void Update(Clip clip, State state, int order)
        {
            Clip = clip;
            pin.Visibility = clip.Pinned ? Visibility.Visible : Visibility.Collapsed;
            // Names the computer only when it is another one.
            var ago = Words.Ago(clip.Copied);
            origin.Text = clip.Source == state.Name ? ago : clip.Source + Words.T(", ", "，") + ago;
            AutomationProperties.SetName(this, Clip.Title);
            AutomationProperties.SetHelpText(this, origin.Text);
            Number(order);
        }

        public void Tall(double height) { if (frame != null) frame.Height = height; }

        /// Its place among the chosen ones; 0 if it is not one.
        public void Number(int order)
        {
            back.Background = order > 0 ? Look.Ink(0.13) : Brushes.Transparent;
            badge.Visibility = order > 0 ? Visibility.Visible : Visibility.Collapsed;
            origin.Visibility = order > 0 ? Visibility.Collapsed : Visibility.Visible;
            if (order > 0) { number.Text = order.ToString(); pop.To(1); } else pop.Jump(0);
        }

        /// Decodes at the size shown, not the full screenshot.
        public async void Load(string file)
        {
            if (picture == null || loading != null) return;
            loading = file;
            double wide = Clip.Width, high = Clip.Height;
            var image = await Task.Run(() =>
            {
                try
                {
                    var b = new BitmapImage();
                    b.BeginInit();
                    b.CacheOption = BitmapCacheOption.OnLoad;
                    b.CreateOptions = BitmapCreateOptions.IgnoreColorProfile;
                    // It fills at most 352 by 140 on a screen at up to twice the size.
                    if (wide / high > 352 / 140.0) b.DecodePixelHeight = (int)Math.Min(high, 280);
                    else b.DecodePixelWidth = (int)Math.Min(wide, 704);
                    b.UriSource = new Uri(file);
                    b.EndInit();
                    b.Freeze();
                    return b;
                }
                catch (Exception) { return null; } // Deleted meanwhile, or damaged.
            });
            if (loading == file) picture.ImageSource = image;
        }

        public void Forget()
        {
            loading = null;
            if (picture != null) picture.ImageSource = null;
        }
    }
}
