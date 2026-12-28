using System;
using System.Reflection;
using System.Runtime.Versioning;
using System.Threading;
using System.Windows;
using System.Windows.Interop;

[assembly: AssemblyTitle("HubClip")]
[assembly: AssemblyProduct("HubClip")]
[assembly: TargetFramework(".NETFramework,Version=v4.8")]

namespace HubClip
{
    static class Program
    {
        const int HotKey = 0x0312;

        [STAThread]
        static int Main(string[] arguments)
        {
            var app = new Application { ShutdownMode = ShutdownMode.OnExplicitShutdown };
            if (arguments.Length == 2 && arguments[0] == "--snapshot")
            {
                app.Startup += (s, e) => Snapshot.Draw(arguments[1]);
                return app.Run();
            }
            // Starting it again opens the panel of the one that runs.
            using (var gate = new Mutex(false, WindowsInstall.InstallLock))
            {
                if (!WindowsInstall.Take(gate, 0)) return 0;
                var ownsGate = true;
                try
                {
                    using (var quit = new EventWaitHandle(false, EventResetMode.AutoReset, WindowsInstall.QuitEvent))
                    using (var show = new EventWaitHandle(false, EventResetMode.AutoReset, WindowsInstall.OpenEvent, out var first))
                    {
                        if (!first)
                        {
                            // Windows lets only the program just started come to the front.
                            Native.AllowSetForegroundWindow(-1);
                            show.Set();
                            return 0;
                        }
                        gate.ReleaseMutex();
                        ownsGate = false;
                        app.Startup += (s, e) => Start(app, show, quit);
                        return app.Run();
                    }
                }
                finally { if (ownsGate) gate.ReleaseMutex(); }
            }
        }

        static void Start(Application app, EventWaitHandle show, EventWaitHandle quit)
        {
            Look.Follow();
            Core.Start();
            Words.Speak(Core.State.Preferences.Language);
            var panel = new Panel();
            Settings settings = null;
            void Used(object sender, DependencyPropertyChangedEventArgs e) => Core.Used(panel.IsVisible || settings?.IsVisible == true);
            void OpenSettings()
            {
                if (settings == null)
                {
                    settings = new Settings(panel.Tint, panel.Preview);
                    settings.IsVisibleChanged += Used;
                }
                settings.Show();
                settings.Activate();
                Native.SetForegroundWindow(new WindowInteropHelper(settings).Handle);
            }
            void Quit()
            {
                settings?.Finish();
                app.Shutdown();
            }
            panel.IsVisibleChanged += Used;
            panel.Settings = OpenSettings;
            var tray = new Tray(panel, OpenSettings, Quit);
            Core.Updated += () => { if (Words.Speak(Core.State.Preferences.Language)) panel.Speak(); };
            var opening = ThreadPool.RegisterWaitForSingleObject(show, (o, timedOut) => app.Dispatcher.BeginInvoke(new Action(panel.Reveal)), null, -1, false);
            var quitting = ThreadPool.RegisterWaitForSingleObject(quit, (o, timedOut) => app.Dispatcher.BeginInvoke(new Action(Quit)), null, -1, true);
            app.Exit += (s, e) => { opening.Unregister(null); quitting.Unregister(null); tray.Dispose(); };

            // Ctrl+Alt+V, once however long it is held.
            ComponentDispatcher.ThreadFilterMessage += (ref MSG m, ref bool handled) =>
            {
                if (m.message != HotKey) return;
                handled = true;
                panel.Toggle(false);
            };
            var registered = Native.RegisterHotKey(IntPtr.Zero, 1, 0x4003, 0x56);
            if (Core.Problem != null) Notice.Show(Core.Problem);
            else if (!registered)
                Notice.Show(Words.T("Ctrl+Alt+V is taken by another program.", "Ctrl+Alt+V 已被别的程序占用。"));
        }
    }
}
