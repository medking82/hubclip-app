using System;
using System.Reflection;
using System.Runtime.Versioning;
using System.Threading;
using System.Windows;
using System.Windows.Interop;

[assembly: AssemblyTitle("HubClip")]
[assembly: AssemblyProduct("HubClip")]
[assembly: AssemblyCopyright("© 2026 medking82. GPL-3.0-only.")]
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
            // Starting it again reveals the wizard or panel of the one that runs.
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
            var setup = new SetupModel(Core.AskSetup);
            SetupWindow wizard = null;
            var reopenSetup = false;
            Item? reopenAt = null;
            void UpdateUsed() => Core.Used(panel.IsVisible || settings?.IsVisible == true || wizard?.IsVisible == true);
            void Used(object sender, DependencyPropertyChangedEventArgs e) => UpdateUsed();
            void OpenSetup(Item? item)
            {
                if (wizard == null)
                {
                    setup.Open(item);
                    if (!setup.IsOpen)
                    {
                        reopenSetup = true;
                        reopenAt = item;
                        return;
                    }
                    wizard = new SetupWindow(setup);
                    wizard.IsVisibleChanged += Used;
                    wizard.Closed += (s, e) => { wizard = null; UpdateUsed(); };
                }
                else if (item != null) setup.Open(item);
                wizard.Reveal();
            }
            void Reveal()
            {
                if (wizard != null) wizard.Reveal();
                else panel.Reveal();
            }
            void OpenSettings()
            {
                if (settings == null)
                {
                    settings = new Settings(panel.Tint, panel.Preview, openSetup: OpenSetup);
                    settings.IsVisibleChanged += Used;
                }
                settings.Show();
                settings.Activate();
                Native.SetForegroundWindow(new WindowInteropHelper(settings).Handle);
            }
            void Quit()
            {
                reopenSetup = false;
                setup.Finish();
                settings?.Finish();
                app.Shutdown();
            }
            setup.Changed += () =>
            {
                if (!reopenSetup || setup.Locked) return;
                reopenSetup = false;
                OpenSetup(reopenAt);
            };
            panel.IsVisibleChanged += Used;
            panel.Settings = OpenSettings;
            var tray = new Tray(panel, OpenSettings, Quit);
            Core.Updated += () =>
            {
                if (Words.Speak(Core.State.Preferences.Language)) panel.Speak();
                wizard?.Speak();
            };
            var opening = ThreadPool.RegisterWaitForSingleObject(show, (o, timedOut) => app.Dispatcher.BeginInvoke(new Action(Reveal)), null, -1, false);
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
            else
            {
                if (!registered) Notice.Show(Words.T("Ctrl+Alt+V is taken by another program.", "Ctrl+Alt+V 已被别的程序占用。"));
                if (Core.State.NeedsSetup) OpenSetup(null);
            }
        }
    }
}
