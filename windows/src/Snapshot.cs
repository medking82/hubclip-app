using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;

namespace HubClip
{
    /// `HubClip --snapshot folder` draws the interface with sample content. It
    /// neither starts the core nor touches the clipboard.
    static class Snapshot
    {
        public static void Draw(string folder)
        {
            folder = Path.GetFullPath(folder);
            Directory.CreateDirectory(folder);
            var now = DateTime.UtcNow;
            Clip Sample(string id, string text, string source, int seconds, bool pinned = false) => new Clip
            {
                Id = id, Text = text, Source = source, Copied = now.AddSeconds(-seconds), Pinned = pinned,
                Kind = text == null ? Kind.Image : Clip.IsLink(text) ? Kind.Link : Kind.Text, Width = 1920, Height = 1080,
            };
            var wall = new DrawingVisual();
            using (var c = wall.RenderOpen())
                c.DrawRectangle(new LinearGradientBrush(Color.FromRgb(0x5b, 0x8d, 0xd6), Color.FromRgb(0xe8, 0xa8, 0x7c), 60), null, new Rect(0, 0, 400, 600));
            var picture = Render(wall, 400, 600, 1);
            Save(picture, Path.Combine(folder, "1.png"));
            Core.Pretend(new State
            {
                Folder = folder, Name = "This computer", Side = "Here", Tv = true, TvReachable = true, Screens = new[] { new ScreenInfo { Name = "LG TV" } },
                Clips = new List<Clip>
                {
                    Sample("0", "会议改到周四下午 3 点，地点不变。", "This computer", 5),
                    Sample("1", null, "Other computer", 120),
                    Sample("2", "cargo test --workspace", "Other computer", 360, true),
                    Sample("3", "https://www.rust-lang.org/learn", "This computer", 1080),
                    Sample("4", "麦克风接 Hub 最右边那个口，鼠标接收器插在它旁边。", "This computer", 2460),
                },
            });
            Words.Speak("Chinese");
            foreach (var dark in new[] { false, true })
                foreach (var (name, transparency, chosen) in new[] { ("panel", 0.3, new string[0]), ("picked", 0.3, new[] { "0", "2" }), ("solid", 0, new string[0]), ("clear", 1, new string[0]) })
                {
                    Look.Set(dark, dark);
                    Core.State.Preferences.Transparency = transparency;
                    var panel = new Panel();
                    var view = panel.Pose(picture, new Rect(0, 0, 400, 600), new Size(400, 560), "0", chosen);
                    panel.Content = null;
                    var size = new Size(448, 608);
                    for (var i = 0; i < 2; i++)
                    {
                        view.Measure(size);
                        view.Arrange(new Rect(size));
                        view.UpdateLayout();
                        panel.Settle();
                        Wait(400);
                    }
                    System.Windows.Documents.TextElement.SetFontFamily(view, Look.Font);
                    view.UpdateLayout();
                    Save(Render(view, 448, 608, 2), Path.Combine(folder, name + "-" + (dark ? "dark" : "light") + ".png"));
                }
            foreach (var (name, width, height) in new[] { ("1080p", 1920, 1080), ("1440p", 2560, 1440), ("4k", 3840, 2160) })
                foreach (var scale in new[] { 1, 1.5, 2 })
                    foreach (var changing in new[] { false, true })
                        Desktop(Path.Combine(folder, $"screen-{name}-{scale * 100}{(changing ? "-opacity" : "")}.png"), folder, picture, width, height, scale, changing);
            foreach (var language in new[] { "English", "Chinese" })
            {
                foreach (var dark in new[] { false, true })
                    foreach (var tv in new[] { false, true })
                        Sheet(folder, language, dark, tv, 2, "settings-" + (dark ? "dark" : "light") + (tv ? "-tv" : "") + (language == "Chinese" ? "-zh" : ""));
                foreach (var percent in new[] { 100, 150, 200 })
                    Sheet(folder, language, false, true, percent / 100.0, $"settings-{percent}" + (language == "Chinese" ? "-zh" : ""));
            }
            Setup(folder);
            Application.Current.Shutdown();
        }

        /// The settings as one long page.
        static void Sheet(string folder, string language, bool dark, bool tv, double scale, string name)
        {
            Look.Set(dark, dark);
            Words.Speak(language);
            Core.Pretend(new State { Tv = tv, TvReachable = tv,
                Screens = tv ? new[] { new ScreenInfo { Name = Words.T("Living Room TV", "客厅电视") } }.Concat(SetupSamples.Monitors(1)).ToArray() : new ScreenInfo[0],
                Linked = tv ? true : (bool?)null, Version = "1.0.0", Update = tv ? "Newest" : null,
                Preferences = new Preferences { Language = language } });
            var settings = new Settings(snapshot: true);
            var view = (FrameworkElement)settings.Content;
            settings.Content = null;
            var frame = new System.Windows.Controls.Border { Background = Look.Paper, Child = view };
            System.Windows.Documents.TextElement.SetFontFamily(frame, Look.Font);
            VisualTreeHelper.SetRootDpi(frame, new DpiScale(scale, scale));
            frame.Measure(new Size(Settings.ViewWidth, double.PositiveInfinity));
            var height = (int)Math.Ceiling(frame.DesiredSize.Height);
            frame.Arrange(new Rect(0, 0, Settings.ViewWidth, height));
            frame.UpdateLayout();
            Save(Render(frame, Settings.ViewWidth, height, scale), Path.Combine(folder, name + ".png"));
            settings.Close();
        }

        static void Setup(string folder)
        {
            void Draw(SetupSamples.Fixture fixture, double scale, string suffix)
            {
                var view = SetupWindow.Pose(fixture, scale);
                var image = Render(view, SetupWindow.ViewWidth, SetupWindow.ViewHeight, scale);
                Save(image, Path.Combine(folder, $"setup-{fixture.Name}-{suffix}.png"));
            }

            foreach (var language in new[] { "English", "Chinese" })
            {
                Words.Speak(language);
                var fixtures = SetupSamples.Fixtures();
                foreach (var dark in new[] { false, true })
                {
                    Look.Set(dark, dark);
                    var suffix = (dark ? "dark-" : "light-") + Words.T("en", "zh");
                    foreach (var fixture in fixtures) Draw(fixture, 2, suffix);
                }
                if (language != "Chinese") continue;
                Look.Set(false, false);
                foreach (var fixture in fixtures)
                    if (fixture.Name == "code" || fixture.Name == "hdmiPick" || fixture.Name == "check" || fixture.Name == "join")
                        foreach (var percent in new[] { 100, 150, 200 }) Draw(fixture, percent / 100.0, percent.ToString());
            }
        }

        /// A made-up desktop, to see how much of it HubClip takes: the panel, or
        /// the settings with the panel beside them while opacity is changed.
        static void Desktop(string file, string folder, BitmapSource wall, int width, int height, double scale, bool changing)
        {
            Look.Set(false, false);
            Words.Speak("Chinese");
            var all = new Size(width / scale, height / scale);
            var area = new Rect(0, 0, all.Width, all.Height - 48);
            var desk = new Canvas { Background = new ImageBrush(wall) { Stretch = Stretch.Fill } };
            void Put(FrameworkElement part, Rect at)
            {
                (part.Width, part.Height) = (at.Width, at.Height);
                Canvas.SetLeft(part, at.X);
                Canvas.SetTop(part, at.Y);
                desk.Children.Add(part);
            }
            Rect Middle(Size size) => new Rect(new Point((area.Width - size.Width) / 2, (area.Height - size.Height) / 2), size);
            Put(new Border { Background = Look.Paper, Opacity = 0.8 }, new Rect(0, area.Height, area.Width, 48));

            var state = Core.State;
            state.Preferences.Transparency = 0.3;
            (state.Tv, state.TvReachable, state.Linked) = (true, true, true);
            (state.Version, state.Update) = ("1.0.0", "Newest");
            Core.Pretend(state);
            var settings = new Settings(snapshot: true);
            var inside = (FrameworkElement)settings.Content;
            settings.Content = null;
            settings.Close();
            inside.Measure(new Size(Settings.ViewWidth, double.PositiveInfinity));
            var window = Middle(new Size(Settings.ViewWidth, Math.Min(inside.DesiredSize.Height + 31, Fit.Settings(area.Size))));

            var fit = Fit.Panel(area.Size);
            var place = changing ? new Rect(Fit.Beside(window, fit, area), fit) : Middle(fit);
            var part = new Rect(place.X / all.Width * wall.Width, place.Y / all.Height * wall.Height, place.Width / all.Width * wall.Width, place.Height / all.Height * wall.Height);
            var panel = new Panel();
            var view = panel.Pose(wall, part, fit, "0");
            panel.Content = null;
            place.Inflate(24, 24);
            Put(new Border { Child = view }, place);
            if (changing)
            {
                var title = Look.Text(settings.Title, 12);
                title.Margin = new Thickness(12, 0, 0, 0);
                title.Height = 31;
                DockPanel.SetDock(title, Dock.Top);
                var frame = new DockPanel { Background = Look.Paper };
                frame.Children.Add(title);
                frame.Children.Add(inside);
                Put(frame, window);
            }
            System.Windows.Documents.TextElement.SetFontFamily(desk, Look.Font);
            for (var i = 0; i < 2; i++)
            {
                desk.Measure(all);
                desk.Arrange(new Rect(all));
                desk.UpdateLayout();
                panel.Settle();
                Wait(300);
            }
            Save(Render(desk, all.Width, all.Height, scale), file);
        }

        static void Wait(int milliseconds)
        {
            var frame = new DispatcherFrame();
            var timer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(milliseconds) };
            timer.Tick += (s, e) => { timer.Stop(); frame.Continue = false; };
            timer.Start();
            Dispatcher.PushFrame(frame);
        }

        static BitmapSource Render(Visual visual, double width, double height, double scale)
        {
            var image = new RenderTargetBitmap((int)Math.Round(width * scale), (int)Math.Round(height * scale), 96 * scale, 96 * scale, PixelFormats.Pbgra32);
            image.Render(visual);
            image.Freeze();
            return image;
        }

        static void Save(BitmapSource image, string file)
        {
            var encoder = new PngBitmapEncoder();
            encoder.Frames.Add(BitmapFrame.Create(image));
            using (var to = File.Create(file)) encoder.Save(to);
        }
    }
}
