using System;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace HubClip
{
    static class Native
    {
        [StructLayout(LayoutKind.Sequential)]
        public struct Box
        {
            public int Left, Top, Right, Bottom;
            public int Width => Right - Left;
            public int Height => Bottom - Top;
        }
        [StructLayout(LayoutKind.Sequential)]
        public struct Dot { public int X, Y; }
        [StructLayout(LayoutKind.Sequential)]
        struct MonitorInfo { public int Size; public Box All, Work; public int Flags; }
        [StructLayout(LayoutKind.Sequential)]
        struct KeyInput
        {
            public int Type;
            public Key Key;
        }
        [StructLayout(LayoutKind.Sequential)]
        struct Key
        {
            public ushort Code, Scan;
            public uint Flags, Time;
            public IntPtr Extra;
            public int Pad1, Pad2; // As large as the mouse's, the largest kind.
        }
        [StructLayout(LayoutKind.Sequential)]
        struct BitmapHeader
        {
            public int Size, Width, Height;
            public short Planes, Bits;
            public int Compression, ImageSize, XPels, YPels, Used, Important;
        }

        [DllImport("user32")] public static extern IntPtr GetForegroundWindow();
        [DllImport("user32")] public static extern bool SetForegroundWindow(IntPtr window);
        [DllImport("user32")] public static extern bool AllowSetForegroundWindow(int process);
        [DllImport("user32")] public static extern bool GetCursorPos(out Dot at);
        [DllImport("user32")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int w, int h, uint flags);
        [DllImport("user32")] public static extern bool GetWindowRect(IntPtr window, out Box box);
        [DllImport("user32", SetLastError = true)] public static extern bool RegisterHotKey(IntPtr window, int id, uint modifiers, uint key);
        [DllImport("user32")] public static extern bool DestroyIcon(IntPtr icon);
        [DllImport("user32")] static extern IntPtr MonitorFromPoint(Dot at, uint flags);
        [DllImport("user32")] static extern bool GetMonitorInfoW(IntPtr monitor, ref MonitorInfo info);
        [DllImport("shcore")] static extern int GetDpiForMonitor(IntPtr monitor, int kind, out uint x, out uint y);
        [DllImport("user32")] static extern short GetAsyncKeyState(int key);
        [DllImport("user32")] static extern uint SendInput(uint count, KeyInput[] inputs, int size);
        [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
        [DllImport("user32")] static extern int SetWindowLongW(IntPtr window, int index, int value);
        [DllImport("user32")] static extern int GetWindowLongW(IntPtr window, int index);
        [DllImport("kernel32")] static extern IntPtr OpenProcess(uint access, bool inherit, uint id);
        [DllImport("kernel32")] static extern bool CloseHandle(IntPtr handle);
        [DllImport("kernel32")] static extern IntPtr GetCurrentProcess();
        [DllImport("advapi32")] static extern bool OpenProcessToken(IntPtr process, uint access, out IntPtr token);
        [DllImport("advapi32")] static extern bool GetTokenInformation(IntPtr token, int kind, out int value, int size, out int needed);
        [DllImport("dwmapi")] static extern int DwmSetWindowAttribute(IntPtr window, int attribute, ref int value, int size);
        [DllImport("user32")] static extern IntPtr GetDC(IntPtr window);
        [DllImport("user32")] static extern int ReleaseDC(IntPtr window, IntPtr dc);
        [DllImport("gdi32")] static extern IntPtr CreateCompatibleDC(IntPtr dc);
        [DllImport("gdi32")] static extern bool DeleteDC(IntPtr dc);
        [DllImport("gdi32")] static extern IntPtr CreateDIBSection(IntPtr dc, ref BitmapHeader header, uint usage, out IntPtr bits, IntPtr section, uint offset);
        [DllImport("gdi32")] static extern IntPtr SelectObject(IntPtr dc, IntPtr item);
        [DllImport("gdi32")] static extern bool DeleteObject(IntPtr item);
        [DllImport("gdi32")] static extern int SetStretchBltMode(IntPtr dc, int mode);
        [DllImport("gdi32")] static extern bool StretchBlt(IntPtr to, int x, int y, int w, int h, IntPtr from, int fx, int fy, int fw, int fh, uint how);

        /// The screen a point is on: whole, without the taskbar, and its scale.
        public static (Box All, Box Work, double Scale) Screen(Dot at)
        {
            var monitor = MonitorFromPoint(at, 2); // The nearest.
            var info = new MonitorInfo { Size = Marshal.SizeOf<MonitorInfo>() };
            GetMonitorInfoW(monitor, ref info);
            GetDpiForMonitor(monitor, 0, out var dpi, out _);
            return (info.All, info.Work, dpi == 0 ? 1 : dpi / 96.0);
        }

        /// Keeps a window out of Alt+Tab.
        public static void HideFromSwitcher(IntPtr window) => SetWindowLongW(window, -20, GetWindowLongW(window, -20) | 0x80);
        /// Lets clicks and the keyboard pass a window by.
        public static int PassThrough(IntPtr window) => SetWindowLongW(window, -20, GetWindowLongW(window, -20) | 0x08000000 | 0x20 | 0x80);
        public static void RestoreStyle(IntPtr window, int style) => SetWindowLongW(window, -20, style);

        public static void DarkTitle(Window window)
        {
            var dark = Look.Dark ? 1 : 0;
            var handle = new WindowInteropHelper(window).Handle;
            if (DwmSetWindowAttribute(handle, 20, ref dark, 4) != 0) DwmSetWindowAttribute(handle, 19, ref dark, 4);
        }

        /// Presses Ctrl+V. Keys the user still holds would turn it into another
        /// shortcut, so those are let go first.
        public static void PressPaste()
        {
            var keys = new System.Collections.Generic.List<KeyInput>();
            void Add(int code, bool up) => keys.Add(new KeyInput { Type = 1, Key = new Key { Code = (ushort)code, Flags = up ? 2u : 0 } });
            foreach (var held in new[] { 0xA0, 0xA1, 0xA4, 0xA5, 0x5B, 0x5C }) // Shift, Alt, Windows.
                if (GetAsyncKeyState(held) < 0) Add(held, true);
            Add(0x11, false);
            Add(0x56, false);
            Add(0x56, true);
            Add(0x11, true);
            SendInput((uint)keys.Count, keys.ToArray(), Marshal.SizeOf<KeyInput>());
        }

        /// Windows drops key presses sent to a program with more rights than
        /// this one, and does not say so.
        public static bool TakesKeys(IntPtr window)
        {
            if (Elevated(GetCurrentProcess()) == true) return true;
            GetWindowThreadProcessId(window, out var id);
            var process = OpenProcess(0x1000, false, id);
            if (process == IntPtr.Zero) return true;
            try { return Elevated(process) == false; }
            finally { CloseHandle(process); }
        }

        static bool? Elevated(IntPtr process)
        {
            if (!OpenProcessToken(process, 8, out var token)) return null;
            try { return GetTokenInformation(token, 20, out var value, 4, out _) ? value != 0 : (bool?)null; }
            finally { CloseHandle(token); }
        }

        /// How much smaller the picture behind the glass is.
        public const int Shrunk = 8;

        /// What a screen shows now, small and blurred.
        public static BitmapSource Blurred(Box screen)
        {
            int w = screen.Width / Shrunk, h = screen.Height / Shrunk;
            var header = new BitmapHeader { Size = 40, Width = w, Height = -h, Planes = 1, Bits = 32 };
            var from = GetDC(IntPtr.Zero);
            var to = CreateCompatibleDC(from);
            var bitmap = CreateDIBSection(to, ref header, 0, out var bits, IntPtr.Zero, 0);
            try
            {
                if (bitmap == IntPtr.Zero) return null;
                var old = SelectObject(to, bitmap);
                SetStretchBltMode(to, 4); // Averages rather than skips.
                var done = StretchBlt(to, 0, 0, w, h, from, screen.Left, screen.Top, screen.Width, screen.Height, 0x00CC0020);
                SelectObject(to, old);
                if (!done) return null;
                var pixels = new byte[w * h * 4];
                Marshal.Copy(bits, pixels, 0, pixels.Length);
                for (var pass = 0; pass < 3; pass++)
                {
                    pixels = Smear(pixels, w, h, 4, w * 4);
                    pixels = Smear(pixels, h, w, w * 4, 4);
                }
                var image = BitmapSource.Create(w, h, 96, 96, PixelFormats.Bgr32, null, pixels, w * 4);
                image.Freeze();
                return image;
            }
            finally
            {
                DeleteObject(bitmap);
                DeleteDC(to);
                ReleaseDC(IntPtr.Zero, from);
            }
        }

        /// One average along each line; three each way look like a real blur.
        static byte[] Smear(byte[] from, int length, int lines, int step, int next)
        {
            const int Reach = 3, Width = 2 * Reach + 1;
            var to = new byte[from.Length];
            Parallel.For(0, lines, line =>
            {
                for (var channel = 0; channel < 3; channel++)
                {
                    var start = line * next + channel;
                    int At(int i) => from[start + Math.Max(0, Math.Min(length - 1, i)) * step];
                    var sum = 0;
                    for (var i = -Reach; i <= Reach; i++) sum += At(i);
                    for (var i = 0; i < length; i++)
                    {
                        to[start + i * step] = (byte)(sum / Width);
                        sum += At(i + Reach + 1) - At(i - Reach);
                    }
                }
            });
            return to;
        }
    }
}
