using System;
using System.Linq;
using System.Security;
using System.Windows;
using System.Windows.Controls;
using static HubClip.SetupControls;
using static HubClip.Words;

namespace HubClip
{
    sealed partial class SetupPages
    {
        /// Login stays outside the three counted checks and uses Windows' own setting.
        Action Check()
        {
            var rows = new StackPanel();
            var screens = new StackPanel();
            ScreenInfo[] shown = null;
            rows.Children.Add(screens);
            var checkedRows = new[] { Item.Screens, Item.Hub, Item.Peer };
            var updates = new Action[checkedRows.Length];
            for (var i = 0; i < checkedRows.Length; i++)
            {
                var index = i;
                var item = checkedRows[i];
                var name = item switch
                {
                    Item.Screens or Item.Tv or Item.Input => T("Screens", "屏幕"),
                    Item.Hub => T("Hub button", "Hub 按钮"),
                    Item.Peer => T("Other computer", "另一台电脑"),
                };

                var setup = Capsule(T("Set Up Now", "现在设置"), () => actions.Model.Open(item), sample, Pill.Small);
                System.Windows.Automation.AutomationProperties.SetName(setup, T("Set Up Now, ", "现在设置，") + name);
                var accessory = Wrap(setup, 17);
                var (row, mark, value) = CheckRow(name, accessory);
                rows.Children.Add(row);
                updates[i] = () =>
                {
                    var ready = View.Checked[index];
                    // Each screen has a row of its own.
                    row.Visibility = Visible(item != Item.Screens || !ready);
                    mark.Show(ready ? Mark.Ready : Mark.Missing);
                    value.Text = ready ? CheckValue(item) : T("Skipped", "已跳过");
                    accessory.Visibility = Visible(!ready);
                    setup.IsEnabled = !Locked;
                };
            }

            var loginName = AtLogin;
            LoginSwitch = Login(loginName, SetLogin, sample);
            var (loginRow, loginMark, _) = CheckRow(loginName, Wrap(LoginSwitch, 14));
            rows.Children.Add(loginRow);
            Add(Page, rows, 14);
            return () =>
            {
                if (shown == null || shown.Length != View.Screens.Length || !shown.Zip(View.Screens, (a, b) => a.Same(b)).All(same => same))
                {
                    shown = View.Screens;
                    screens.Children.Clear();
                    foreach (var screen in shown)
                    {
                        var (row, mark, value) = CheckRow(screen.Name, new Grid { Visibility = Visibility.Collapsed }, true);
                        mark.Show(screen.Enabled ? Mark.Ready : Mark.Off);
                        value.Text = SetupWords.InputOf(screen);
                        screens.Children.Add(row);
                    }
                }
                foreach (var update in updates) update();
                loginMark.Show(actions.Login ? Mark.Ready : Mark.Off);
                LoginSwitch.IsChecked = actions.Login;
            };
        }

        string CheckValue(Item item) => item switch
        {
            Item.Screens or Item.Tv or Item.Input => "",
            Item.Hub => View.Replug ? T("Works; a replug may switch too", "可以用，插线时也可能切") : T("Known", "已认识"),
            Item.Peer => string.Format(T("{0}, shares the clipboard", "{0}，共用剪贴板"), View.Peer ?? T("Other one", "另一台")),
        };

        static (DockPanel Row, StatusMark Mark, TextBlock Value) CheckRow(string name, Grid accessory, bool yields = false)
        {
            var row = new DockPanel { Height = 42 };
            var mark = new StatusMark { VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0, 0, 12, 0) };
            var title = SetupLook.Text(name, 15, 24, FontWeights.Medium, false);
            title.VerticalAlignment = VerticalAlignment.Center;
            title.Margin = new Thickness(0, 0, 12, 0);
            accessory.Margin = new Thickness(12, 0, 0, 0);
            accessory.VerticalAlignment = VerticalAlignment.Center;
            DockPanel.SetDock(accessory, Dock.Right);
            row.Children.Add(mark);
            if (!yields) row.Children.Add(title);
            row.Children.Add(accessory);
            var value = SetupLook.Text("", 15, 24, FontWeights.Normal, false, SetupLook.Dim);
            value.TextAlignment = TextAlignment.Right;
            value.VerticalAlignment = VerticalAlignment.Center;
            if (yields) DockPanel.SetDock(value, Dock.Right);
            row.Children.Add(value);
            // A long name gives way to the input beside it.
            if (yields) row.Children.Add(title);
            return (row, mark, value);
        }

        void SetLogin(bool on)
        {
            if (sample) return;
            try { WindowsInstall.StartAtLogin(on, WindowsInstall.Executable); }
            catch (Exception e) when (e is SecurityException || e is UnauthorizedAccessException || e is System.IO.IOException)
            {
                // Read back what Windows kept and report the failure without a path or account name.
            }
            actions.LoginFailed = !ReadLogin() || actions.Login != on;
            Update();
            LoginChanged?.Invoke();
        }

        public void RefreshLogin()
        {
            if (!sample && actions.ShowsLogin)
            {
                ReadLogin();
                Update();
            }
        }

        bool ReadLogin()
        {
            try { actions.Login = WindowsInstall.StartsAtLogin; return true; }
            catch (Exception e) when (e is SecurityException || e is UnauthorizedAccessException || e is System.IO.IOException)
            {
                actions.LoginFailed = true;
                return false;
            }
        }
    }
}
