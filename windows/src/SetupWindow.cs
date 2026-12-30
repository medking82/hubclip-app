using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Threading;
using static HubClip.Words;

namespace HubClip
{
    /// The native window owns focus and placement while the model keeps asking the core.
    sealed class SetupWindow : Window
    {
        public const double ViewWidth = 520, ViewHeight = 680;
        static readonly Thickness ShadowSpace = new Thickness(44, 26, 44, 62);

        readonly SetupActions actions;
        readonly Grid frame = new Grid();
        readonly Border surface;
        readonly Grid layout = new Grid();
        readonly Border footer = new Border();
        readonly ScrollViewer scroll = new ScrollViewer
        {
            Focusable = false, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            VerticalScrollBarVisibility = ScrollBarVisibility.Hidden, Margin = new Thickness(-6, 0, -6, 0),
        };
        readonly SetupPicture picture;
        readonly TextBlock live;
        readonly bool sample;
        Button closeButton;
        readonly Grid closeSlot = new Grid { Height = 48 };
        SetupPages pages;
        Step step;
        string monitor;
        bool expired, busy, refitting, needsFocus = true;
        string language, announcement;
        (int Left, int Top, int Right, int Bottom, double Scale)? lastScreen;

        public SetupWindow(SetupModel model) : this(model, null) { }

        SetupWindow(SetupModel model, SetupSamples.Fixture fixture)
        {
            sample = fixture != null;
            actions = new SetupActions(model);
            actions.ResetEditor();
            if (sample)
            {
                actions.Address = fixture.Address;
                for (var i = 0; i < Math.Min(fixture.Typed.Length, actions.Digits.Length); i++)
                    actions.Digits[i] = fixture.Typed[i].ToString();
                actions.Login = fixture.Login;
                if (fixture.ChoosesNothing) actions.ChooseNothing();
            }

            Title = "HubClip";
            WindowStyle = WindowStyle.None;
            ResizeMode = ResizeMode.NoResize;
            AllowsTransparency = true;
            Background = Brushes.Transparent;
            UseLayoutRounding = true;
            FontFamily = Look.Font;
            Width = ViewWidth + ShadowSpace.Left + ShadowSpace.Right;
            Height = ViewHeight + ShadowSpace.Top + ShadowSpace.Bottom;
            Content = frame;

            if (!sample)
            {
                // A separate empty caster keeps page animations out of the blurred layer.
                var shadow = new DropShadowEffect { BlurRadius = 44, ShadowDepth = 18, Direction = 270 };
                var caster = SetupControls.Plate(28, Brushes.Black);
                caster.Margin = ShadowSpace;
                caster.Effect = shadow;
                caster.IsHitTestVisible = false;
                frame.Children.Add(caster);
                void Theme()
                {
                    shadow.Color = Look.Dark ? Colors.Black : Color.FromRgb(20, 30, 45);
                    shadow.Opacity = Look.Dark ? 0.50 : 0.28;
                }
                Theme();
                Look.Changed += Theme;
                Closed += (s, e) => Look.Changed -= Theme;
            }

            var contents = new Grid();
            contents.Children.Add(layout);
            surface = SetupControls.Plate(28, null, contents);
            surface.Margin = sample ? default : ShadowSpace;
            surface.Background = SetupLook.Window(surface);
            var edge = SetupControls.Plate(28, null);
            edge.BorderBrush = SetupLook.Edge;
            edge.BorderThickness = new Thickness(1);
            edge.IsHitTestVisible = false;
            contents.Children.Add(edge);
            frame.Children.Add(surface);
            layout.Margin = new Thickness(28, 0, 28, 24);

            picture = new SetupPicture(model.View, actions.ChosenScreens, sample);
            layout.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            layout.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            layout.RowDefinitions.Add(new RowDefinition());
            layout.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            Grid.SetRow(picture, 1);
            Grid.SetRow(scroll, 2);
            Grid.SetRow(footer, 3);
            layout.Children.Add(closeSlot);
            layout.Children.Add(picture);
            layout.Children.Add(scroll);
            layout.Children.Add(footer);
            Rebuild();

            if (sample) return;
            live = new TextBlock { Opacity = 0, Width = 1, Height = 1, IsHitTestVisible = false,
                HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Top };
            AutomationProperties.SetLiveSetting(live, AutomationLiveSetting.Polite);
            contents.Children.Add(live);
            SetupControls.FollowMotion(picture, () => { if (Look.Still) Picture(); });
            model.Changed += Changed;
            Closed += (s, e) =>
            {
                model.Changed -= Changed;
                model.Close();
            };
            Loaded += (s, e) => { pages.RefreshLogin(); FocusFirst(); Announce(); };
            Activated += (s, e) => { pages.RefreshLogin(); if (needsFocus) FocusFirst(); Announce(); };
            DpiChanged += (s, e) => QueueRefit();
            LocationChanged += (s, e) => QueueRefit();
            PreviewMouseDown += MouseDownInWindow;
            PreviewKeyDown += KeyDownInWindow;
        }

        /// Reuses the exact content, with no shadow, native window or polling.
        public static FrameworkElement Pose(SetupSamples.Fixture fixture, double scale)
        {
            var window = new SetupWindow(new SetupModel(null, fixture.View), fixture);
            var view = window.surface;
            window.frame.Children.Remove(view);
            window.Close();
            // WPF lays nothing out below a window that never showed, until it hangs somewhere else.
            var root = new Grid();
            root.Children.Add(view);
            VisualTreeHelper.SetRootDpi(root, new DpiScale(scale, scale));
            var size = new Size(ViewWidth, ViewHeight);
            root.Measure(size);
            root.Arrange(new Rect(size));
            root.UpdateLayout();
            return root;
        }

        public void Reveal()
        {
            Show();
            Activate();
            Native.SetForegroundWindow(new WindowInteropHelper(this).Handle);
        }

        public void Speak()
        {
            if (language != T("en", "zh")) Changed();
        }

        void Rebuild()
        {
            language = T("en", "zh");
            step = actions.Model.View.Step;
            expired = actions.Model.View.DigitsOver;
            monitor = actions.Model.View.Monitor;
            busy = actions.Model.View.MonitorBusy;
            closeButton = SetupControls.Close(Close, sample);
            var close = SetupControls.Wrap(closeButton, 16);
            close.HorizontalAlignment = HorizontalAlignment.Right;
            close.VerticalAlignment = VerticalAlignment.Center;
            close.Margin = new Thickness(0, 0, -10, 0);
            closeSlot.Children.Clear();
            closeSlot.Children.Add(close);

            pages = new SetupPages(actions, Close, sample);
            pages.LoginChanged += Announce;
            pages.Chosen += Picture;
            scroll.Content = pages.Page;
            footer.Child = pages.Footer;
            scroll.ScrollToTop();
        }

        void Changed()
        {
            var view = actions.Model.View;
            // Two monitors in a row are asked on the same page.
            var next = step != view.Step || view.AsksMonitor && monitor != view.Monitor;
            if (next || language != T("en", "zh"))
            {
                if (next) actions.ResetEditor();
                Rebuild();
                pages.RefreshLogin();
                FocusFirst();
            }
            else
            {
                pages.Update();
                if (expired != view.DigitsOver || busy != view.MonitorBusy)
                {
                    (expired, busy) = (view.DigitsOver, view.MonitorBusy);
                    FocusFirst();
                }
            }
            Picture();
            Announce();
        }

        void Picture() => picture.Update(actions.Model.View, actions.ChosenScreens);

        void Announce()
        {
            if (live == null || !IsLoaded) return;
            var view = actions.Model.View;
            var message = string.Join(" ", new[] { SetupWords.Title(view), SetupWords.Body(view),
                    view.Step == Step.TvFound ? string.Join(", ", view.Tvs.Concat(view.Monitors)) : "",
                    view.MonitorBusy ? T("Asking the monitor", "正在问显示器") : "", pages.Joining, actions.Problem }
                .Where(value => value.Length != 0));
            if (announcement == message) return;
            announcement = message;
            live.Text = message;
            AutomationProperties.SetName(live, message);
            UIElementAutomationPeer.CreatePeerForElement(live)?.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
        }

        void FocusFirst()
        {
            needsFocus = true;
            // A fresh page needs layout before the editor can take keyboard focus.
            var showing = pages;
            Dispatcher.BeginInvoke(DispatcherPriority.Input, new Action(() =>
            {
                if (needsFocus && pages == showing && IsActive)
                {
                    needsFocus = false;
                    (pages.First ?? closeButton).Focus();
                }
            }));
        }

        protected override void OnSourceInitialized(EventArgs e)
        {
            base.OnSourceInitialized(e);
            // The graphics card left Settings blank on a laptop with two of them.
            var source = (HwndSource)PresentationSource.FromVisual(this);
            source.CompositionTarget.RenderMode = RenderMode.SoftwareOnly;
            source.AddHook(ScreenMessage);
            Native.GetCursorPos(out var at);
            Refit(source.Handle, at, true);
        }

        IntPtr ScreenMessage(IntPtr window, int message, IntPtr w, IntPtr l, ref bool handled)
        {
            if (message == 0x007e || message == 0x001a) QueueRefit(); // Display or work area.
            return IntPtr.Zero;
        }

        void QueueRefit()
        {
            if (refitting) return;
            refitting = true;
            Dispatcher.BeginInvoke(DispatcherPriority.Loaded, new Action(() =>
            {
                refitting = false;
                if (!IsVisible) return;
                var window = new WindowInteropHelper(this).Handle;
                if (Native.GetWindowRect(window, out var box))
                    Refit(window, new Native.Dot { X = box.Left + box.Width / 2,
                        Y = box.Top + (box.Height - (int)((ShadowSpace.Bottom - ShadowSpace.Top) * (lastScreen?.Scale ?? 1))) / 2 }, false);
            }));
        }

        void Refit(IntPtr window, Native.Dot at, bool center)
        {
            var (_, work, scale) = Native.Screen(at);
            var screen = (work.Left, work.Top, work.Right, work.Bottom, scale);
            if (!center && lastScreen.HasValue && lastScreen.Value == screen) return;
            lastScreen = screen;
            var height = Math.Min(ViewHeight, Math.Max(330, work.Height / scale - 32));
            Height = height + ShadowSpace.Top + ShadowSpace.Bottom;
            int Px(double dip) => (int)Math.Round(dip * scale);
            var left = work.Left + (work.Width - Px(ViewWidth)) / 2;
            var top = work.Top + (work.Height - Px(height)) / 2;
            if (!center && Native.GetWindowRect(window, out var box))
            {
                left = box.Left + Px(ShadowSpace.Left);
                if (work.Height >= Px(height))
                    top = Math.Max(work.Top, Math.Min(work.Bottom - Px(height), box.Top + Px(ShadowSpace.Top)));
            }
            Native.SetWindowPos(window, IntPtr.Zero, left - Px(ShadowSpace.Left), top - Px(ShadowSpace.Top),
                Px(Width), Px(Height), 0x0014);
        }

        void MouseDownInWindow(object sender, MouseButtonEventArgs e)
        {
            surface.SetValue(SetupControls.KeyboardProperty, false);
            if (e.ChangedButton != MouseButton.Left || e.LeftButton != MouseButtonState.Pressed) return;
            for (var part = e.OriginalSource as DependencyObject; part != null; part = VisualTreeHelper.GetParent(part))
            {
                if (part is ButtonBase || part is TextBox || part is ScrollBar) return;
                if (part == surface)
                {
                    DragMove();
                    e.Handled = true;
                    return;
                }
                if (!(part is Visual)) return;
            }
        }

        void KeyDownInWindow(object sender, KeyEventArgs e)
        {
            var key = e.Key;
            if (key == Key.System && e.SystemKey == Key.F4 && (Keyboard.Modifiers & ModifierKeys.Alt) != 0)
            {
                e.Handled = true;
                if (!e.IsRepeat) Close();
                return;
            }
            if ((Keyboard.Modifiers & (ModifierKeys.Alt | ModifierKeys.Windows)) != 0) return;
            surface.SetValue(SetupControls.KeyboardProperty, true);
            if ((Keyboard.Modifiers & ModifierKeys.Control) != 0) return;
            var focused = Keyboard.FocusedElement;
            switch (key)
            {
                case Key.Tab:
                    var order = TabStops(layout).ToList();
                    var index = order.IndexOf(focused as Control);
                    var delta = (Keyboard.Modifiers & ModifierKeys.Shift) == 0 ? 1 : -1;
                    var next = index < 0 ? (delta == 1 ? 0 : order.Count - 1) : (index + delta + order.Count) % order.Count;
                    order[next].Focus();
                    break;
                case Key.Enter:
                    if (!e.IsRepeat)
                    {
                        if (focused is RadioButton port) port.IsChecked = true;
                        else if (focused is Button button && button.IsEnabled) button.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                        else pages.PressPrimary();
                    }
                    break;
                case Key.Escape:
                    if (!e.IsRepeat)
                    {
                        if (actions.HasBack) actions.Model.Send(Asks.Back);
                        else Close();
                    }
                    break;
                case Key.Space when e.IsRepeat && !(focused is TextBox):
                    break;
                case Key.Left:
                case Key.Right:
                case Key.Up:
                case Key.Down:
                    if (!Arrow(focused, key)) return;
                    break;
                case Key.Back when pages.DigitBoxes != null && focused is TextBox box:
                    pages.EraseDigit(Array.IndexOf(pages.DigitBoxes, box));
                    break;
                default:
                    return;
            }
            e.Handled = true;
        }

        bool Arrow(IInputElement focused, Key key)
        {
            if (pages.Ports != null && focused is RadioButton port)
            {
                var previous = key == Key.Left || key == Key.Up;
                var next = (Array.IndexOf(pages.Ports, port) + (previous ? pages.Ports.Length - 1 : 1)) % pages.Ports.Length;
                pages.Ports[next].IsChecked = true;
                pages.Ports[next].Focus();
                return true;
            }
            if (pages.DigitBoxes == null || !(focused is TextBox box) || (key != Key.Left && key != Key.Right)) return false;
            var index = Array.IndexOf(pages.DigitBoxes, box);
            if (index < 0) return false;
            pages.FocusDigit(Math.Max(0, Math.Min(5, index + (key == Key.Left ? -1 : 1))));
            return true;
        }

        static IEnumerable<Control> TabStops(DependencyObject root)
        {
            if (root is Control control && (control is ButtonBase || control is TextBox))
            {
                if (control.IsEnabled && control.IsVisible) yield return control;
                yield break;
            }
            foreach (var child in LogicalTreeHelper.GetChildren(root).OfType<DependencyObject>())
                foreach (var stop in TabStops(child))
                    yield return stop;
        }
    }
}
