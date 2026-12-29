using System;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;

namespace HubClip
{
    /// Keeps the wizard's brushes in place so open windows can follow the theme.
    static class SetupLook
    {
        public static readonly SolidColorBrush Blue = new SolidColorBrush();
        public static readonly SolidColorBrush Ink = new SolidColorBrush();
        public static readonly SolidColorBrush Dim = new SolidColorBrush();
        public static readonly SolidColorBrush Soft = new SolidColorBrush();
        public static readonly SolidColorBrush Softer = new SolidColorBrush();
        public static readonly SolidColorBrush Edge = new SolidColorBrush();
        public static readonly SolidColorBrush Main = Ink;
        public static readonly SolidColorBrush OnMain = new SolidColorBrush();

        static readonly GradientStopCollection stops = new GradientStopCollection
        {
            new GradientStop(Colors.Transparent, 0),
            new GradientStop(Colors.Transparent, 0.48),
            new GradientStop(Colors.Transparent, 1),
        };

        static SetupLook()
        {
            Apply();
            Look.Changed += Apply;
        }

        static void Apply()
        {
            var dark = Look.Dark;
            Blue.Color = Rgb(dark ? 0x3d9bff : 0x0a7cff);
            Ink.Color = Rgb(dark ? 0xf3f3f4 : 0x1b1c1e);
            Dim.Color = Rgb(dark ? 0xd3d1d1 : 0x45474b);
            var wash = dark ? Colors.White : Ink.Color;
            Soft.Color = Softer.Color = Edge.Color = wash;
            Soft.Opacity = dark ? 0.14 : 0.10;
            Softer.Opacity = dark ? 0.07 : 0.055;
            Edge.Opacity = 0.14;
            OnMain.Color = Rgb(dark ? 0x1b1c1e : 0xf7f7f7);
            stops[0].Color = Rgb(dark ? 0x33465e : 0xc9daf0);
            stops[1].Color = Rgb(dark ? 0x47434a : 0xdedbe3);
            stops[2].Color = Rgb(dark ? 0x5c493c : 0xf3dfd0);
        }

        static Color Rgb(int rgb) => Color.FromRgb((byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb);

        /// Uses the projections of the corners so the CSS angle holds at any height.
        public static LinearGradientBrush Window(FrameworkElement surface)
        {
            var brush = new LinearGradientBrush(stops) { MappingMode = BrushMappingMode.Absolute };
            var angle = 165 * Math.PI / 180;
            var direction = new Vector(Math.Sin(angle), -Math.Cos(angle));
            void SizeTo(Size size)
            {
                var middle = new Point(size.Width / 2, size.Height / 2);
                var half = (Math.Abs(direction.X) * size.Width + Math.Abs(direction.Y) * size.Height) / 2;
                brush.StartPoint = middle - half * direction;
                brush.EndPoint = middle + half * direction;
            }

            SizeTo(surface.RenderSize);
            surface.SizeChanged += (s, e) => SizeTo(e.NewSize);
            return brush;
        }

        /// The Chinese face knows no weight between regular and bold, so what stands beside it is bold too.
        public static FontWeight Strong => Words.T("en", "zh") == "zh" ? FontWeights.Bold : FontWeights.SemiBold;

        /// Gives wrapped copy the same line height as the design.
        public static TextBlock Text(string text, double size, double lineHeight, FontWeight weight,
            bool wrap = true, Brush foreground = null) => new TextBlock
        {
            Text = text,
            FontFamily = Look.Font,
            FontSize = size,
            LineHeight = lineHeight,
            LineStackingStrategy = LineStackingStrategy.BlockLineHeight,
            FontWeight = weight,
            Foreground = foreground ?? Ink,
            TextWrapping = wrap ? TextWrapping.Wrap : TextWrapping.NoWrap,
            TextTrimming = wrap ? TextTrimming.None : TextTrimming.CharacterEllipsis,
        };
    }
}
