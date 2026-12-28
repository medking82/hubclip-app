using System;
using System.IO;
using System.Reflection;
using System.Threading;
using Microsoft.Win32;

namespace HubClip
{
    static class WindowsInstall
    {
        public const string OpenEvent = @"Local\HubClip.Open";
        public const string QuitEvent = @"Local\HubClip.Quit";
        public const string InstallLock = @"Local\HubClip.Install";
        const string Run = @"Software\Microsoft\Windows\CurrentVersion\Run";
        /// Where Windows keeps what Task Manager and its settings switched off.
        const string Approved = @"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
        const string Name = "HubClip";

        public static string Executable => Assembly.GetEntryAssembly().Location;
        public static string SettingsFolder => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), Name);
        public static string DataFolder => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), Name);
        public static string ProgramFolder => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Programs", Name);
        public static string Quote(string path) => "\"" + path + "\"";

        public static bool StartsAtLogin
        {
            get
            {
                using (var key = Registry.CurrentUser.OpenSubKey(Run))
                using (var approved = Registry.CurrentUser.OpenSubKey(Approved))
                    return key?.GetValue(Name) is string && !(approved?.GetValue(Name) is byte[] b && b.Length > 0 && (b[0] & 1) != 0);
            }
        }

        public static void StartAtLogin(bool start, string executable)
        {
            using (var key = Registry.CurrentUser.CreateSubKey(Run))
            {
                if (start) key.SetValue(Name, Quote(executable));
                else key.DeleteValue(Name, false);
            }
            using (var approved = Registry.CurrentUser.OpenSubKey(Approved, true)) approved?.DeleteValue(Name, false);
        }

        public static bool Take(Mutex gate, int milliseconds)
        {
            try { return gate.WaitOne(milliseconds); }
            catch (AbandonedMutexException) { return true; }
        }
    }
}
