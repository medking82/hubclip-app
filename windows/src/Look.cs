using System;
using System.Collections.Generic;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Markup;
using System.Windows.Media;
using Microsoft.Win32;

namespace HubClip
{
    /// Colours that follow Windows between light and dark, and shared parts.
    static class Look
    {
        public static readonly Color Lit = Color.FromRgb(0x3f, 0x9b, 0xff);
        public static readonly FontFamily Font = new FontFamily("Segoe UI Variable Text, Segoe UI, Microsoft YaHei UI");
        /// Glyphs from the icon font Windows 11 or 10 has.
        public static readonly FontFamily Icons = new FontFamily("Segoe Fluent Icons, Segoe MDL2 Assets");

        public static bool Dark { get; private set; }
        public static bool TaskbarDark { get; private set; }
        public static event Action Changed;

        static readonly Dictionary<double, SolidColorBrush> inks = new Dictionary<double, SolidColorBrush>();
        /// The window's own colour, and the text on a filled button.
        public static readonly SolidColorBrush Paper = new SolidColorBrush();
        public static readonly SolidColorBrush Card = new SolidColorBrush();

        /// The text's colour, or a wash of it.
        public static SolidColorBrush Ink(double alpha = 1)
        {
            if (!inks.TryGetValue(alpha, out var brush)) inks[alpha] = brush = new SolidColorBrush(InkColor(alpha));
            return brush;
        }

        static Color InkColor(double alpha)
        {
            var v = (byte)(Dark ? 0xf4 : 0x1a);
            return Color.FromArgb((byte)Math.Round(alpha * 255), v, v, v);
        }

        public static void Follow()
        {
            Set(!Reads("AppsUseLightTheme"), !Reads("SystemUsesLightTheme"));
            SystemEvents.UserPreferenceChanged += (s, e) =>
                Application.Current?.Dispatcher.BeginInvoke(new Action(() => Set(!Reads("AppsUseLightTheme"), !Reads("SystemUsesLightTheme"))));
        }

        static bool Reads(string light)
        {
            using (var key = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"))
                return !(key?.GetValue(light) is int value) || value != 0;
        }

        public static void Set(bool dark, bool taskbarDark)
        {
            if (Paper.Color.A != 0 && dark == Dark && taskbarDark == TaskbarDark) return;
            (Dark, TaskbarDark) = (dark, taskbarDark);
            Paper.Color = dark ? Color.FromRgb(0x20, 0x21, 0x24) : Color.FromRgb(0xf7, 0xf7, 0xf8);
            Card.Color = dark ? Color.FromRgb(0x2b, 0x2c, 0x30) : Colors.White;
            foreach (var ink in inks) ink.Value.Color = InkColor(ink.Key);
            Changed?.Invoke();
        }

        /// Animations are switched off in Windows.
        public static bool Still => !SystemParameters.ClientAreaAnimation;

        public static TextBlock Text(string text, double size = 14, double alpha = 1) => new TextBlock
        {
            Text = text,
            FontSize = size,
            Foreground = Ink(alpha),
            TextTrimming = TextTrimming.CharacterEllipsis,
            VerticalAlignment = VerticalAlignment.Center,
        };

        static readonly ControlTemplate bare = (ControlTemplate)Parse("<ControlTemplate TargetType='Button'><ContentPresenter/></ControlTemplate>");

        public static object Parse(string xaml)
        {
            var context = new ParserContext();
            context.XmlnsDictionary.Add("", "http://schemas.microsoft.com/winfx/2006/xaml/presentation");
            context.XmlnsDictionary.Add("x", "http://schemas.microsoft.com/winfx/2006/xaml");
            return XamlReader.Parse(xaml, context);
        }

        /// Listening from outside, through a property descriptor, would keep every
        /// discarded button alive.
        sealed class PressButton : Button
        {
            public Action Pressed;
            protected override void OnIsPressedChanged(DependencyPropertyChangedEventArgs e)
            {
                base.OnIsPressedChanged(e);
                Pressed?.Invoke();
            }
        }

        /// A button that gives a little when pressed and springs back.
        public static Button Springy(FrameworkElement content, Action click, double pressed = 0.94)
        {
            var button = new PressButton
            {
                Content = content,
                Template = bare,
                Focusable = false,
                RenderTransformOrigin = new Point(0.5, 0.5),
            };
            var scale = new ScaleTransform(1, 1);
            button.RenderTransform = scale;
            var spring = new Spring(1, 0.22, 0.4, v => scale.ScaleX = scale.ScaleY = v);
            // `IsPressed` also falls when the pointer leaves with the button held.
            button.Pressed = () => spring.To(button.IsPressed ? pressed : 1);
            if (click != null) button.Click += (s, e) => click();
            return button;
        }

        public static Button Capsule(string text, Action click)
        {
            var label = Text(text, 13);
            label.FontWeight = FontWeights.Medium;
            var button = Springy(new Border
            {
                Background = Ink(0.13),
                CornerRadius = new CornerRadius(17),
                Padding = new Thickness(16, 0, 16, 1),
                Height = 34,
                Child = label,
            }, click);
            button.IsEnabledChanged += (s, e) => button.Opacity = button.IsEnabled ? 1 : 0.5;
            return button;
        }
    }

    /// A value that moves like a spring and can be sent elsewhere at any moment
    /// without losing its speed.
    sealed class Spring
    {
        readonly Action<double> apply;
        readonly double stiffness, damping;
        double value, speed, target;
        TimeSpan last;
        bool running;

        /// `duration` is one swing in seconds; `bounce` runs from none, 0, to 1.
        public Spring(double start, double duration, double bounce, Action<double> apply)
        {
            var pace = 2 * Math.PI / duration;
            stiffness = pace * pace;
            damping = 2 * pace * (1 - bounce);
            value = target = start;
            this.apply = apply;
        }

        public double Target => target;

        public void To(double wanted)
        {
            target = wanted;
            if (Look.Still) { Jump(wanted); return; }
            if (running || (value == target && speed == 0)) return;
            running = true;
            last = TimeSpan.Zero;
            CompositionTarget.Rendering += Step;
        }

        public void Jump(double wanted)
        {
            if (running) CompositionTarget.Rendering -= Step;
            running = false;
            (value, target, speed) = (wanted, wanted, 0);
            apply(value);
        }

        void Step(object sender, EventArgs e)
        {
            var now = ((RenderingEventArgs)e).RenderingTime;
            if (now == last) return;
            // After a stall it goes on from where it was rather than leaping.
            var left = last == TimeSpan.Zero ? 1 / 60.0 : Math.Min((now - last).TotalSeconds, 0.05);
            last = now;
            for (; left > 0; left -= 0.002)
            {
                var t = Math.Min(left, 0.002);
                speed += (stiffness * (target - value) - damping * speed) * t;
                value += speed * t;
            }
            var near = Math.Max(Math.Abs(target), 1) * 0.0005;
            if (Math.Abs(target - value) < near && Math.Abs(speed) < near * 20) { Jump(target); return; }
            apply(value);
        }
    }

    /// The hub and its two lights: this computer on the left, the other on the right.
    sealed class HubIcon : FrameworkElement
    {
        string side;
        public string Side { set { side = value; InvalidateVisual(); } }

        public HubIcon() { Width = 30; Height = 16; VerticalAlignment = VerticalAlignment.Center; }

        protected override void OnRender(DrawingContext c)
            => Draw(c, side, Look.Ink(), Look.Ink(0.7));

        public static void Draw(DrawingContext c, string side, Brush outline, Brush dim)
        {
            c.DrawRoundedRectangle(null, new Pen(outline, 1.3), new Rect(0.75, 0.75, 28.5, 14.5), 7.25, 7.25);
            Light(c, 10, side == "Here", dim);
            Light(c, 20, side == "Away", dim);
        }

        static void Light(DrawingContext c, double x, bool on, Brush dim)
        {
            if (on) c.DrawEllipse(new SolidColorBrush(Look.Lit), null, new Point(x, 8), 2.6, 2.6);
            else c.DrawEllipse(null, new Pen(dim, 1.2), new Point(x, 8), 2.1, 2.1);
        }
    }
}
