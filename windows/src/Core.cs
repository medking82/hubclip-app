using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Threading;

namespace HubClip
{
    enum Kind { Text, Image, Link }

    sealed class Clip
    {
        public string Id, Text, Source;
        public int Width, Height;
        public DateTime Copied;
        public bool Pinned;
        public Kind Kind;

        public string Title => Kind == Kind.Image ? Words.T("Image", "图片") + $" {Width} × {Height}" : title ?? (title = Shorten(Text));
        string title;

        /// Pinyin keyboards show "rust" as "ru's't" until it is chosen.
        public bool Matches(string query) => query.Length == 0 || Has(query)
            || query.Trim('\'').Contains("'") && Has(query.Replace("'", ""));

        bool Has(string part) => Holds(Kind == Kind.Image ? Title : Text, part) || Holds(Source, part);

        static bool Holds(string text, string part) => text.IndexOf(part, StringComparison.CurrentCultureIgnoreCase) >= 0;

        static string Shorten(string text)
        {
            var start = text.TrimStart();
            return (start.Length > 300 ? start.Substring(0, 300) : start).TrimEnd();
        }

        public static bool IsLink(string text) => text.Length < 2048 && !text.Any(char.IsWhiteSpace)
            && Uri.TryCreate(text, UriKind.Absolute, out var url)
            && (url.Scheme == "http" || url.Scheme == "https") && url.Host.Length > 0;
    }

    sealed class Preferences
    {
        public int Limit = 200;
        public string Language = "System";
        public double Transparency = 0.3;
        public bool SkipsPrivate = true, ClearsAtLogin = true, Updates = true;

        public Preferences Clone() => (Preferences)MemberwiseClone();
    }

    /// What the core last said. Null where it does not know.
    sealed class State
    {
        public List<Clip> Clips = new List<Clip>();
        public string Folder = "", Name = "", Version = "", Side;
        public bool Tv, NeedsSetup;
        /// All that are set up, also those switched off.
        public ScreenInfo[] Screens = Array.Empty<ScreenInfo>();
        /// Some screen follows the hub's button.
        public bool Follows => Tv || Screens.Any(screen => screen.Enabled);
        public bool? TvReachable, Linked;
        public Preferences Preferences = new Preferences();
        /// As the core names it: a word, or a word with a detail. Null if this
        /// copy does not update itself.
        public object Update;

        public string ImageFile(Clip clip) => Path.Combine(Folder, clip.Id + ".png");
    }

    /// The Rust core, which does all the work. It answers in the JSON that
    /// `crates/core/src/local.rs` describes.
    static class Core
    {
        const string Library = "hubclip_core_windows.dll";
        [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
        delegate void Changed();
        [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
        static extern IntPtr hubclip_start(Changed changed);
        [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
        static extern IntPtr hubclip_ask(byte[] request);
        [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
        static extern IntPtr hubclip_example(byte[] request);
        [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
        static extern void hubclip_free(IntPtr text);
        [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
        static extern void hubclip_used([MarshalAs(UnmanagedType.U1)] bool open);

        public static State State { get; private set; } = new State();
        /// Set when HubClip cannot run, such as after a mistake in its settings.
        public static string Problem { get; private set; }
        /// Raised on the interface's thread.
        public static event Action Updated;

        static Changed changed; // The core keeps calling it, so it must stay.
        static Dispatcher main;
        static int asking;
        static bool running;

        public static void Start()
        {
            main = Dispatcher.CurrentDispatcher;
            changed = Refresh;
            try
            {
                Problem = Take(hubclip_start(changed));
                running = true;
                if (Problem == null)
                {
                    State = Ask("State");
                    Refresh();
                }
            }
            catch (Exception e) { Problem = e.Message; }
        }

        /// Fetches the state once, however many changes come together.
        static void Refresh()
        {
            if (Interlocked.Exchange(ref asking, 1) == 1) return;
            Task.Run(() =>
            {
                Interlocked.Exchange(ref asking, 0);
                try { Send("State"); }
                catch (Exception e) { main.BeginInvoke(new Action(() => Show(null, e.Message))); }
            });
        }

        public static Task Pin(Clip clip, bool pinned) => Run(Name("Pin", new object[] { clip.Id, pinned }));
        public static Task Remove(Clip clip) => Run(Name("Remove", clip.Id));
        public static Task Clear() => Run("Clear");
        public static Task ShowOnTv() => Run("ShowOnTv");
        public static Task Pair() => Run("Pair");
        public static Task Enable(ScreenInfo screen, bool on) => Run(Name("EnableScreen", new[] { screen.Id, on }));
        public static Task Remove(ScreenInfo screen) => Run(Name("RemoveScreen", screen.Id));
        public static Task Update() => Run("Update");
        /// Whether a window is open. An update waits until none is.
        public static void Used(bool open) { if (running) hubclip_used(open); }
        /// Done once it is on the clipboard.
        public static Task Copy(Clip clip) => Run(Name("Copy", clip.Id));

        /// Wizard answers can contain digits, so they stay out of the app's state.
        public static Task<SetupView> AskSetup(object ask) =>
            Task.Run(() => SetupView.Read(Exchange(Name("Setup", ask), hubclip_ask)));

        /// For drawing the wizard without starting the core.
        public static SetupView Example(Step step, bool joined, string tv, string peer) =>
            SetupView.Read(Exchange(new { step = step.ToString(), joined, tv, peer }, hubclip_example));

        public static SetupView Example(Step step, string tv, ScreenInfo[] monitors, string peer) =>
            SetupView.Read(Exchange(new
            {
                step = step.ToString(), joined = false, tv, peer,
                monitors = monitors.Select(m => new { screen = m.Id, name = m.Name, input = m.Input, enabled = m.Enabled }),
            }, hubclip_example));

        public static Task Prefer(Preferences p) => Run(Name("Prefer", new Dictionary<string, object>
        {
            ["limit"] = p.Limit,
            ["language"] = p.Language,
            ["transparency"] = p.Transparency,
            ["skips_private"] = p.SkipsPrivate,
            ["clears_at_login"] = p.ClearsAtLogin,
            ["updates"] = p.Updates,
        }));

        static object Name(string request, object value) => new Dictionary<string, object> { [request] = value };

        static Task Run(object request) => Task.Run(() => Send(request));

        static long last, shown;

        static void Send(object request)
        {
            var number = Interlocked.Increment(ref last);
            var state = Ask(request);
            main.BeginInvoke(new Action(() =>
            {
                // A slow answer must not replace a newer one.
                if (number < shown) { Refresh(); return; }
                shown = number;
                Show(state, null);
            }));
        }

        static State Ask(object request) => Read(Exchange(request, hubclip_ask));

        static Dictionary<string, object> Exchange(object request, Func<byte[], IntPtr> call)
        {
            var json = new JavaScriptSerializer { MaxJsonLength = int.MaxValue };
            var text = Take(call(Encoding.UTF8.GetBytes(json.Serialize(request) + "\0")));
            var answer = (Dictionary<string, object>)json.DeserializeObject(text);
            if (answer.TryGetValue("Err", out var error)) throw new InvalidOperationException((string)error);
            return (Dictionary<string, object>)answer["Ok"];
        }

        static void Show(State state, string problem)
        {
            if (state != null) State = state;
            Problem = problem;
            Updated?.Invoke();
        }

        /// For drawing the interface without the core.
        public static void Pretend(State state) => State = state;

        static string Take(IntPtr text)
        {
            if (text == IntPtr.Zero) return null;
            var length = 0;
            while (Marshal.ReadByte(text, length) != 0) length++;
            var bytes = new byte[length];
            Marshal.Copy(text, bytes, 0, length);
            hubclip_free(text);
            return Encoding.UTF8.GetString(bytes);
        }

        static State Read(Dictionary<string, object> s)
        {
            var p = (Dictionary<string, object>)s["preferences"];
            s.TryGetValue("needs_setup", out var needsSetup);
            s.TryGetValue("screens", out var screens);
            return new State
            {
                Clips = ((object[])s["entries"]).Cast<Dictionary<string, object>>().Select(ReadClip).ToList(),
                Folder = (string)s["folder"],
                Name = (string)s["name"],
                Side = (string)s["side"],
                Tv = (bool)s["follows"],
                NeedsSetup = needsSetup is bool needed && needed,
                Screens = screens == null ? Array.Empty<ScreenInfo>() : ScreenInfo.ReadAll(screens),
                TvReachable = (bool?)s["tv_reachable"],
                Linked = (bool?)s["linked"],
                Version = (string)s["version"],
                Update = s["update"],
                Preferences = new Preferences
                {
                    Limit = Convert.ToInt32(p["limit"]),
                    Language = (string)p["language"],
                    Transparency = Convert.ToDouble(p["transparency"]),
                    SkipsPrivate = (bool)p["skips_private"],
                    ClearsAtLogin = (bool)p["clears_at_login"],
                    Updates = (bool)p["updates"],
                },
            };
        }

        static Clip ReadClip(Dictionary<string, object> e)
        {
            var content = (Dictionary<string, object>)e["content"];
            var clip = new Clip
            {
                Id = (string)e["id"],
                Source = (string)e["source"],
                Copied = new DateTime(1970, 1, 1, 0, 0, 0, DateTimeKind.Utc).AddMilliseconds(Convert.ToInt64(e["copied"])),
                Pinned = (bool)e["pinned"],
            };
            if (content.TryGetValue("Text", out var text))
            {
                clip.Text = (string)text;
                clip.Kind = Clip.IsLink(clip.Text) ? Kind.Link : Kind.Text;
            }
            else
            {
                var size = (Dictionary<string, object>)content["Image"];
                clip.Kind = Kind.Image;
                clip.Width = Convert.ToInt32(size["width"]);
                clip.Height = Convert.ToInt32(size["height"]);
            }
            return clip;
        }
    }
}
