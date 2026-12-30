using System;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using Drawing = System.Drawing;
using Forms = System.Windows.Forms;

namespace HubClip
{
    sealed class Tray : IDisposable
    {
        [DllImport("user32", CharSet = CharSet.Unicode)]
        static extern IntPtr FindWindow(string name, string title);
        [DllImport("user32")] static extern uint GetDpiForWindow(IntPtr window);
        [DllImport("user32")] static extern int GetSystemMetricsForDpi(int index, uint dpi);
        [DllImport("user32")] static extern int GetSystemMetrics(int index);
        [DllImport("user32", CharSet = CharSet.Unicode)]
        static extern uint PrivateExtractIcons(string file, int index, int width, int height, out IntPtr icon, IntPtr id, uint count, uint flags);

        readonly Forms.NotifyIcon item = new Forms.NotifyIcon { Text = "HubClip" };
        readonly DispatcherTimer watch = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
        ContextMenu menu;
        Drawing.Icon icon;
        (int size, bool dark, bool tv, string side) drawn;

        public Tray(Panel panel, Action settings, Action quit)
        {
            item.MouseClick += (s, e) =>
            {
                if (e.Button == Forms.MouseButtons.Left) panel.Toggle(true);
                if (e.Button != Forms.MouseButtons.Right) return;
                if (menu != null) menu.IsOpen = false;
                var next = Menus.New();
                next.Items.Add(Menus.Item(Words.T("Settings…", "设置…"), settings));
                next.Items.Add(Menus.Item(Words.T("Quit HubClip", "退出 HubClip"), quit));
                next.Placement = PlacementMode.MousePoint;
                next.Opened += (sender, args) =>
                {
                    if (PresentationSource.FromVisual(next) is HwndSource source)
                        Native.SetForegroundWindow(source.Handle);
                    next.Focus();
                };
                next.Closed += (sender, args) => { if (menu == next) menu = null; };
                menu = next;
                next.IsOpen = true;
            };
            Core.Updated += Draw;
            Look.Changed += Draw;
            watch.Tick += (s, e) => Draw();
            Draw();
            item.Visible = true;
            watch.Start();
        }

        static int SmallIcon()
        {
            try
            {
                var dpi = GetDpiForWindow(FindWindow("Shell_TrayWnd", null));
                if (dpi != 0) return GetSystemMetricsForDpi(49, dpi);
            }
            catch (EntryPointNotFoundException) { }
            return GetSystemMetrics(49);
        }

        void Draw()
        {
            var state = Core.State;
            var wanted = (Math.Max(16, SmallIcon()), state.Follows && Look.TaskbarDark, state.Follows, state.Follows ? state.Side : null);
            if (drawn == wanted) return;
            drawn = wanted;
            IntPtr handle;
            if (drawn.tv) handle = DrawHub(drawn.size, drawn.dark, drawn.side);
            else PrivateExtractIcons(WindowsInstall.Executable, 0, drawn.size, drawn.size, out handle, IntPtr.Zero, 1, 0);
            Drawing.Icon next;
            try { next = handle == IntPtr.Zero ? (Drawing.Icon)Drawing.SystemIcons.Application.Clone() : (Drawing.Icon)Drawing.Icon.FromHandle(handle).Clone(); }
            finally { if (handle != IntPtr.Zero) Native.DestroyIcon(handle); }
            item.Icon = next;
            icon?.Dispose();
            icon = next;
        }

        static IntPtr DrawHub(int size, bool dark, string side)
        {
            var drawing = new DrawingVisual();
            using (var c = drawing.RenderOpen())
            {
                var scale = (size - 1.5) / 30;
                c.PushTransform(new TranslateTransform(0.75, (size - 16 * scale) / 2));
                c.PushTransform(new ScaleTransform(scale, scale));
                var channel = (byte)(dark ? 244 : 26);
                HubIcon.Draw(c, side, new SolidColorBrush(Color.FromRgb(channel, channel, channel)),
                    new SolidColorBrush(Color.FromArgb(180, channel, channel, channel)));
                c.Pop();
                c.Pop();
            }
            var image = new RenderTargetBitmap(size, size, 96, 96, PixelFormats.Pbgra32);
            image.Render(drawing);
            using (var bitmap = new Drawing.Bitmap(size, size, Drawing.Imaging.PixelFormat.Format32bppPArgb))
            {
                var pixels = bitmap.LockBits(new Drawing.Rectangle(0, 0, size, size), Drawing.Imaging.ImageLockMode.WriteOnly, bitmap.PixelFormat);
                try { image.CopyPixels(System.Windows.Int32Rect.Empty, pixels.Scan0, pixels.Stride * size, pixels.Stride); }
                finally { bitmap.UnlockBits(pixels); }
                return bitmap.GetHicon();
            }
        }

        public void Dispose()
        {
            watch.Stop();
            if (menu != null) menu.IsOpen = false;
            Core.Updated -= Draw;
            Look.Changed -= Draw;
            item.Dispose();
            icon?.Dispose();
        }
    }
}
