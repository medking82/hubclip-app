using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Runtime.Versioning;
using System.Threading;
using System.Windows.Forms;
using Microsoft.Win32;
using static HubClip.Words;

[assembly: AssemblyTitle("HubClip Setup")]
[assembly: AssemblyProduct("HubClip")]
[assembly: AssemblyCopyright("© 2026 medking82. GPL-3.0-only.")]
[assembly: TargetFramework(".NETFramework,Version=v4.8")]

namespace HubClip
{
    public static class Setup
    {
        const string App = "HubClip.exe";
        const string Dll = "hubclip_core_windows.dll";
        const string Command = "hubclip-command.exe";
        const string Installer = "HubClipSetup.exe";
        static readonly string[] Carried = { App, Dll, Command, "LICENSE.txt", "THIRD-PARTY.txt" };
        const string UninstallKey = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\HubClip";
        static string Folder => WindowsInstall.ProgramFolder;
        static string Shortcut => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Programs), "HubClip.lnk");
        // In a folder that Windows has on every user's PATH, so nothing there changes.
        static string ShortCommand => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), @"Microsoft\WindowsApps\hubclip.exe");
        static string Version => typeof(Setup).Assembly.GetName().Version.ToString(3);

        [STAThread]
        static int Main(string[] args)
        {
            var quiet = args.Contains("/quiet", StringComparer.OrdinalIgnoreCase);
            var uninstall = args.Contains("/uninstall", StringComparer.OrdinalIgnoreCase);
            // A running program cannot delete itself, so a copy elsewhere does it.
            if (uninstall && string.Equals(WindowsInstall.Executable, Path.Combine(Folder, Installer), StringComparison.OrdinalIgnoreCase))
                return Run(quiet, () =>
                {
                    var copy = Path.Combine(Path.GetTempPath(), "HubClipUninstall.exe");
                    File.Copy(WindowsInstall.Executable, copy, true);
                    using (Process.Start(new ProcessStartInfo(copy, "/uninstall" + (quiet ? " /quiet" : "")) { UseShellExecute = false })) { }
                });
            if (uninstall) return RemoveInstalled(quiet);
            return Run(quiet, () =>
            {
                var start = !File.Exists(Path.Combine(Folder, App)) || WindowsInstall.StartsAtLogin;
                if (!quiet && !Choose(ref start)) return;
                var run = !quiet;
                // After a failure the old version is back in place and goes on.
                try { WithAppStopped(() => Install(start), ref run); }
                finally { if (run && File.Exists(Path.Combine(Folder, App))) using (Process.Start(new ProcessStartInfo(Path.Combine(Folder, App)) { UseShellExecute = false, WorkingDirectory = Folder })) { } }
                if (!quiet) MessageBox.Show(T("HubClip is running. Press Ctrl+Alt+V to open it.", "HubClip 已在运行，按 Ctrl+Alt+V 打开。"), "HubClip");
            });
        }

        static int RemoveInstalled(bool quiet) => Run(quiet, () =>
        {
            var removeData = false;
            if (!quiet)
            {
                var answer = MessageBox.Show(T("Remove HubClip and delete its history and settings?\n\nChoose No to remove HubClip and keep your data.",
                    "卸载 HubClip 并删除历史记录和设置？\n\n选择“否”可卸载并保留数据。"),
                    T("Uninstall HubClip", "卸载 HubClip"), MessageBoxButtons.YesNoCancel, MessageBoxIcon.Question, MessageBoxDefaultButton.Button2);
                if (answer == DialogResult.Cancel) return;
                removeData = answer == DialogResult.Yes;
            }
            var ran = false;
            WithAppStopped(() =>
            {
                if (removeData)
                {
                    foreach (var dir in new[] { WindowsInstall.DataFolder, WindowsInstall.SettingsFolder })
                        if (Directory.Exists(dir)) Directory.Delete(dir, true);
                }
                WindowsInstall.StartAtLogin(false, null);
                File.Delete(Shortcut);
                if (File.Exists(ShortCommand)) Retry(() => File.Delete(ShortCommand));
                foreach (var file in Carried.Append(Installer)) Retry(() => File.Delete(Path.Combine(Folder, file)));
                if (Directory.Exists(Folder) && !Directory.EnumerateFileSystemEntries(Folder).Any()) Directory.Delete(Folder);
                Registry.CurrentUser.DeleteSubKeyTree(UninstallKey, false);
            }, ref ran);
        });

        static int Run(bool quiet, Action work)
        {
            try { work(); return 0; }
            catch (Exception e)
            {
                if (!quiet) MessageBox.Show(e.Message, T("HubClip Setup", "HubClip 安装"), MessageBoxButtons.OK, MessageBoxIcon.Error);
                return 1;
            }
        }

        static bool Choose(ref bool start)
        {
            Application.EnableVisualStyles();
            using (var window = new Form
            {
                Text = T("HubClip Setup", "HubClip 安装"), FormBorderStyle = FormBorderStyle.FixedDialog,
                StartPosition = FormStartPosition.CenterScreen, MaximizeBox = false, MinimizeBox = false,
                AutoScaleMode = AutoScaleMode.Dpi, ClientSize = new Size(380, 128),
                Font = new Font("Segoe UI", 10),
            })
            {
                var title = new Label { Text = T("Install HubClip for this Windows account.", "为当前 Windows 账户安装 HubClip。"), AutoSize = true, Location = new Point(18, 16) };
                var login = new CheckBox { Text = T("Start with Windows", "随 Windows 启动"), Checked = start, AutoSize = true, Location = new Point(18, 46) };
                var install = new Button { Text = T("Install", "安装"), DialogResult = DialogResult.OK, Bounds = new Rectangle(178, 86, 85, 28) };
                var cancel = new Button { Text = T("Cancel", "取消"), DialogResult = DialogResult.Cancel, Bounds = new Rectangle(274, 86, 85, 28) };
                window.Controls.AddRange(new Control[] { title, login, install, cancel });
                window.AcceptButton = install;
                window.CancelButton = cancel;
                if (window.ShowDialog() != DialogResult.OK) return false;
                start = login.Checked;
                return true;
            }
        }

        /// Sets `ran` if it was running.
        static void WithAppStopped(Action work, ref bool ran)
        {
            using (var gate = new Mutex(false, WindowsInstall.InstallLock))
            {
                if (!WindowsInstall.Take(gate, 15000)) throw new InvalidOperationException(T("HubClip Setup is already running.", "HubClip 安装程序正在运行。"));
                try
                {
                    if (EventWaitHandle.TryOpenExisting(WindowsInstall.QuitEvent, out var quit))
                        using (quit) quit.Set();
                    var clock = Stopwatch.StartNew();
                    while (EventWaitHandle.TryOpenExisting(WindowsInstall.OpenEvent, out var open))
                    {
                        ran = true;
                        open.Dispose();
                        if (clock.ElapsedMilliseconds >= 10000)
                            throw new InvalidOperationException(T("Quit HubClip and try again.", "请退出 HubClip 后重试。"));
                        Thread.Sleep(50);
                    }
                    work();
                }
                finally { gate.ReleaseMutex(); }
            }
        }

        static void Install(bool start)
        {
            Directory.CreateDirectory(Folder);
            foreach (var left in Directory.GetDirectories(Folder).Where(d => Guid.TryParseExact(Path.GetFileName(d), "N", out _))) TryDelete(left);
            var stage = Directory.CreateDirectory(Path.Combine(Folder, Guid.NewGuid().ToString("N"))).FullName;
            var backup = Directory.CreateDirectory(Path.Combine(stage, "old")).FullName;
            var files = Carried.Append(Installer).ToArray();
            var keepBackup = false;
            try
            {
                foreach (var file in Carried)
                {
                    using (var resource = typeof(Setup).Assembly.GetManifestResourceStream(file))
                    using (var output = File.Create(Path.Combine(stage, file))) resource.CopyTo(output);
                }
                File.Copy(WindowsInstall.Executable, Path.Combine(stage, Installer));
                try
                {
                    foreach (var file in files)
                    {
                        var to = Path.Combine(Folder, file);
                        if (File.Exists(to)) Retry(() => File.Replace(Path.Combine(stage, file), to, Path.Combine(backup, file)));
                        else File.Move(Path.Combine(stage, file), to);
                    }
                }
                catch
                {
                    keepBackup = true;
                    foreach (var file in files.Reverse())
                    {
                        var old = Path.Combine(backup, file);
                        var to = Path.Combine(Folder, file);
                        if (File.Exists(old)) File.Replace(old, to, null);
                        else if (!File.Exists(Path.Combine(stage, file))) File.Delete(to);
                    }
                    keepBackup = false;
                    throw;
                }
            }
            finally { if (!keepBackup) TryDelete(stage); }

            var app = Path.Combine(Folder, App);
            CreateShortcut(app);
            PutShortCommand();
            using (var key = Registry.CurrentUser.CreateSubKey(UninstallKey))
            {
                key.SetValue("DisplayName", "HubClip");
                key.SetValue("DisplayVersion", Version);
                key.SetValue("DisplayIcon", WindowsInstall.Quote(app));
                key.SetValue("InstallLocation", Folder);
                key.SetValue("UninstallString", WindowsInstall.Quote(Path.Combine(Folder, Installer)) + " /uninstall");
                key.SetValue("QuietUninstallString", WindowsInstall.Quote(Path.Combine(Folder, Installer)) + " /uninstall /quiet");
                key.SetValue("NoModify", 1);
                key.SetValue("NoRepair", 1);
                key.SetValue("EstimatedSize", (int)(files.Sum(file => new FileInfo(Path.Combine(Folder, file)).Length) / 1024));
            }
            WindowsInstall.StartAtLogin(start, app);
        }

        /// The full path works without it. It hardly ever changes, so an update
        /// that `hubclip` itself asked for leaves it alone.
        static void PutShortCommand()
        {
            using (var resource = typeof(Setup).Assembly.GetManifestResourceStream("short-command"))
            using (var bytes = new MemoryStream())
            {
                resource.CopyTo(bytes);
                try
                {
                    if (!File.Exists(ShortCommand) || !File.ReadAllBytes(ShortCommand).SequenceEqual(bytes.ToArray()))
                        File.WriteAllBytes(ShortCommand, bytes.ToArray());
                }
                catch (Exception e) when (e is IOException || e is UnauthorizedAccessException) { }
            }
        }

        static void CreateShortcut(string app)
        {
            dynamic shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell"));
            try
            {
                dynamic shortcut = shell.CreateShortcut(Shortcut);
                try
                {
                    shortcut.TargetPath = app;
                    shortcut.WorkingDirectory = Folder;
                    shortcut.Save();
                }
                finally { Marshal.FinalReleaseComObject(shortcut); }
            }
            finally { Marshal.FinalReleaseComObject(shell); }
        }

        /// The old command stays while an AI tool or `hubclip update` runs it. The
        /// next update removes it.
        static void TryDelete(string folder)
        {
            try { Directory.Delete(folder, true); }
            catch (Exception e) when (e is IOException || e is UnauthorizedAccessException) { }
        }

        static void Retry(Action action)
        {
            for (var i = 0; ; i++)
            {
                try { action(); return; }
                catch (IOException) when (i < 20) { Thread.Sleep(50); }
            }
        }
    }
}
