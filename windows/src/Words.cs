using System;
using System.Globalization;

namespace HubClip
{
    /// English, or Simplified Chinese where Windows is in Chinese.
    static class Words
    {
        static bool chinese = SystemIsChinese;

        static bool SystemIsChinese => CultureInfo.InstalledUICulture.TwoLetterISOLanguageName == "zh"
            || CultureInfo.CurrentUICulture.TwoLetterISOLanguageName == "zh";

        /// True if that changed the language.
        public static bool Speak(string language)
        {
            var before = chinese;
            chinese = language == "Chinese" || (language != "English" && SystemIsChinese);
            return before != chinese;
        }

        public static string T(string english, string chineseText) => chinese ? chineseText : english;

        /// One name for the switch, in the settings and in the wizard.
        public static string AtLogin => T("Start with Windows", "随 Windows 启动");

        public static string Ago(DateTime then)
        {
            var past = DateTime.UtcNow - then;
            if (past.TotalMinutes < 1) return T("just now", "刚刚");
            if (past.TotalHours < 1) return (int)past.TotalMinutes + T(" min ago", " 分钟前");
            if (past.TotalDays < 1) return (int)past.TotalHours + T(" h ago", " 小时前");
            return (int)past.TotalDays + T(" d ago", " 天前");
        }
    }
}
