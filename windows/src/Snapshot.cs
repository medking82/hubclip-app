using System;
using System.Collections.Generic;
using System.IO;
using System.Windows;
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
                Folder = folder, Name = "This computer", Side = "Here", Tv = true, TvReachable = true,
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
                    var view = panel.Pose(picture, "0", chosen);
                    panel.Content = null;
                    var size = new Size(448, 648);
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
                    Save(Render(view, 448, 648, 2), Path.Combine(folder, name + "-" + (dark ? "dark" : "light") + ".png"));
                }
            foreach (var dark in new[] { false, true })
                foreach (var tv in new[] { false, true })
                    foreach (var language in new[] { "English", "Chinese" })
                    {
                        Look.Set(dark, dark);
                        Words.Speak(language);
                        Core.Pretend(new State { Tv = tv, TvReachable = tv, Linked = tv ? true : (bool?)null,
                            Version = "1.0.0", Update = tv ? "Newest" : null,
                            Preferences = new Preferences { Language = language } });
                        var settings = new Settings(snapshot: true);
                        var view = (FrameworkElement)settings.Content;
                        settings.Content = null;
                        var frame = new System.Windows.Controls.Border { Background = Look.Paper, Child = view };
                        System.Windows.Documents.TextElement.SetFontFamily(frame, Look.Font);
                        frame.Measure(new Size(Settings.ViewWidth, double.PositiveInfinity));
                        var height = (int)Math.Ceiling(frame.DesiredSize.Height);
                        frame.Arrange(new Rect(0, 0, Settings.ViewWidth, height));
                        frame.UpdateLayout();
                        var name = "settings-" + (dark ? "dark" : "light") + (tv ? "-tv" : "") + (language == "Chinese" ? "-zh" : "");
                        Save(Render(frame, Settings.ViewWidth, height, 2), Path.Combine(folder, name + ".png"));
                        settings.Close();
                    }
            Application.Current.Shutdown();
        }

        static void Wait(int milliseconds)
        {
            var frame = new DispatcherFrame();
            var timer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(milliseconds) };
            timer.Tick += (s, e) => { timer.Stop(); frame.Continue = false; };
            timer.Start();
            Dispatcher.PushFrame(frame);
        }

        static BitmapSource Render(Visual visual, int width, int height, int scale)
        {
            var image = new RenderTargetBitmap(width * scale, height * scale, 96 * scale, 96 * scale, PixelFormats.Pbgra32);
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
