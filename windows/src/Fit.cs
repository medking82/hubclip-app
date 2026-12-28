using System;
using System.Windows;

namespace HubClip
{
    /// How large HubClip may be, before Windows' scaling, on the part of a screen
    /// that the taskbar leaves free. docs/DEVELOPING.md has the rule for every system.
    static class Fit
    {
        public const double Gap = 12, Side = 8;

        public static Size Panel(Size area) => new Size(
            Math.Round(Between(360, area.Width * 0.21, 400)),
            Math.Round(Math.Min(Between(400, area.Height * 0.46, 560), area.Height * 0.7)));

        /// Settings that need more scroll.
        public static double Settings(Size area) => Math.Round(Math.Min(640, area.Height * 0.7));

        /// Where the panel goes to be seen next to another window: on its roomier
        /// side, level with its top. Without room for both they overlap.
        public static Point Beside(Rect other, Size panel, Rect area)
        {
            // In the middle, rounding must not decide.
            var right = area.Right - other.Right > other.Left - area.Left - 2;
            var x = right ? other.Right + Gap : other.Left - Gap - panel.Width;
            return new Point(
                Between(area.Left + Side, x, area.Right - Side - panel.Width),
                Between(area.Top + Side, other.Top, area.Bottom - Side - panel.Height));
        }

        static double Between(double low, double value, double high) => Math.Max(low, Math.Min(value, high));
    }
}
