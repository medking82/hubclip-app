using System;
using System.Globalization;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Media;
using System.Windows.Media.Animation;
using static HubClip.Words;

namespace HubClip
{
    /// Draws the whole scene as one image so its labels and wires have no separate peers.
    sealed class SetupPicture : FrameworkElement
    {
        const double Stroke = 2.5;
        readonly DrawingGroup picture = new DrawingGroup();
        readonly DrawingGroup hereLabel, other, otherSolid, otherDashes,
            otherDimLabel, otherInkLabel, hub, hubFill, badge, badgeLabel;
        readonly Display secondDisplay, display;
        readonly RectangleGeometry badgeShape;
        readonly Cable hdmiHere, hdmiOther, usbHere, usbOther;
        readonly Spring lamp;
        readonly bool sample;
        bool drawn;
        double badgeWidth;
        string hereText, otherText, badgeText;

        public SetupPicture(SetupView view, (bool Tv, string Name)[] found, bool sample = false)
        {
            this.sample = sample;
            Width = 464;
            Height = 200;
            IsHitTestVisible = false;

            hdmiHere = new Cable(picture, 66, 22);
            hdmiOther = new Cable(picture, 398, -22);
            usbHere = new Cable(picture, Line(120, 192, 152));
            usbOther = new Cable(picture, Line(344, 272, 152));

            var ink = new Pen(SetupLook.Ink, Stroke);
            secondDisplay = new Display(picture);
            display = new Display(picture);

            picture.Children.Add(Shape(Outline(12, 122, 108, 60, 17), SetupLook.Softer, ink));
            hereLabel = Layer(picture);

            var computer = Outline(344, 122, 108, 60, 17);
            other = Layer(picture, Shape(computer, SetupLook.Softer));
            otherSolid = Layer(other, Shape(computer, pen: ink));
            otherDashes = Layer(other, Shape(computer, pen: new Pen(SetupLook.Ink, Stroke)
            {
                DashStyle = new DashStyle(new[] { 5 / Stroke, 6 / Stroke }, 0),
            }));
            otherDimLabel = Layer(picture);
            otherInkLabel = Layer(picture);

            var capsule = Outline(192, 132, 80, 40, 20);
            hub = Layer(picture);
            hubFill = Layer(hub, Shape(capsule, SetupLook.Blue));
            hub.Children.Add(Shape(capsule, pen: ink));
            var ring = new Pen(SetupLook.Dim, 2);
            hub.Children.Add(Shape(Circle(219, 5.5), pen: ring));
            hub.Children.Add(Shape(Circle(245, 5.5), pen: ring));
            var slide = new TranslateTransform();
            Layer(hub, Shape(Circle(219, 7.5), SetupLook.Blue)).Transform = slide;
            // Match the slight overshoot of the design's timing curve with the shared spring.
            lamp = new Spring(0, 0.42, 0.38, x => slide.X = x);
            Unloaded += (s, e) => lamp.Jump(lamp.Target);

            badgeShape = new RectangleGeometry(Rect.Empty, 13, 13);
            badge = Layer(picture, Shape(badgeShape, SetupLook.Main));
            badgeLabel = Layer(badge);
            Update(view, found);
        }

        /// Retargets the existing layers so a quick change can interrupt a fade.
        /// `found` are the screens chosen among those found.
        public void Update(SetupView view, (bool Tv, string Name)[] found)
        {
            var scene = new Scene(view, found);
            var animate = drawn && !sample && !Look.Still;
            hdmiHere.Show(scene.LitTv, scene.LitTv && !scene.TvOnPeer, scene.Wired, animate);
            hdmiOther.Show(scene.PeerCable, scene.TvOnPeer, scene.PeerCable, animate);
            usbHere.Show(true, scene.Hub && !scene.Away, scene.HubVisible, animate);
            usbOther.Show(true, scene.Hub && scene.Away, scene.Hub && scene.Peer, animate);

            Fade(other, Faint(scene.Peer), animate);
            Fade(otherSolid, scene.PeerSolid ? 1 : 0, animate);
            Fade(otherDashes, scene.PeerSolid ? 0 : 1, animate);
            Fade(otherDimLabel, scene.Peer ? 0 : 1, animate);
            Fade(otherInkLabel, scene.Peer ? 1 : 0, animate);
            Fade(hub, Faint(scene.HubVisible), animate);
            Fade(hubFill, scene.Learning ? 0.2 : 0, animate);
            Fade(badge, scene.Badge ? 1 : 0, animate);
            var position = scene.Away ? 26 : 0;
            if (!animate) lamp.Jump(position);
            else if (lamp.Target != position) lamp.To(position);

            hereText = T("This PC", "这台 PC");
            otherText = view.Peer ?? T("Other one", "另一台");
            var monitorInput = view.MonitorInput.HasValue ? SetupWords.Input(view.MonitorInput.Value, true) : "?";
            var onScreen = scene.TvOnPeer ? otherText : scene.Wired ? hereText : "";
            // Two names share the room of one, and a monitor's starts with its maker.
            string Brief(int index) => index >= found.Length ? "" : found[index].Tv || !scene.Split ? found[index].Name : found[index].Name.Split(' ')[0];
            var text = view.Step switch
            {
                Step.TvSearch => T("Looking…", "正在找…"),
                Step.TvFound => Brief(0),
                Step.MonitorInput => monitorInput,
                Step.MonitorAllow or Step.MonitorPick or Step.MonitorSilent => "?",
                Step.TvAllow => T("Allow?", "允许吗？"),
                Step.TvNone or Step.HdmiPick => "?",
                Step.Hdmi or Step.HdmiTry => view.HdmiName,
                Step.Join => "",
                Step.Welcome or Step.Learn or Step.Learned or Step.LearnNone or Step.LearnTrace or Step.Code or Step.Check => onScreen,
            };
            var second = view.Step == Step.TvFound ? Brief(1) : onScreen;

            // Every size ends at the same height, and two stand on both sides of the middle.
            var width = scene.Split ? 126 : scene.Monitor ? 140 : 170;
            var top = scene.Split ? 21 : scene.Monitor ? 17 : 5;
            var center = scene.Split ? 163 : 232;
            var size = scene.Split ? 15 : 17;
            var baseline = scene.Split ? 67 : scene.Monitor ? 65 : 59;
            var shown = Faint(scene.TvVisible);
            secondDisplay.Show(second, 464 - center, top, width, size, baseline, scene.Split ? shown : 0, scene.LitTv, animate);
            display.Show(text, center, top, width, size, baseline, shown, scene.LitTv, animate);
            hdmiHere.Reach(center - width / 2 - 1, animate);
            hdmiOther.Reach(465 - center + width / 2, animate);

            badgeText = scene.Monitor ? monitorInput : view.HdmiName;
            badgeWidth = scene.Monitor ? 84 : 72;
            Glide(badgeShape, RectangleGeometry.RectProperty, new Rect(66 - badgeWidth / 2, 76, badgeWidth, 26), animate);
            AutomationProperties.SetName(this, T("How the screens, both computers and the hub are connected", "屏幕、两台电脑和 Hub 的连接图"));
            drawn = true;
            InvalidateVisual();
        }

        protected override void OnRender(DrawingContext drawing)
        {
            secondDisplay.Draw(Label);
            display.Draw(Label);
            Label(hereLabel, hereText, 66, 157, 88, 15, FontWeights.Medium, SetupLook.Ink);
            Label(otherDimLabel, otherText, 398, 157, 88, 15, FontWeights.Medium, SetupLook.Dim);
            Label(otherInkLabel, otherText, 398, 157, 88, 15, FontWeights.Medium, SetupLook.Ink);
            Label(badgeLabel, badgeText, 66, 94, badgeWidth - 2, 13, SetupLook.Strong, SetupLook.OnMain);
            drawing.DrawDrawing(picture);
        }

        protected override void OnDpiChanged(DpiScale oldDpi, DpiScale newDpi)
        {
            base.OnDpiChanged(oldDpi, newDpi);
            InvalidateVisual();
        }

        void Label(DrawingGroup layer, string value, double x, double baseline, double width, double size,
            FontWeight weight, Brush color)
        {
            using (var drawing = layer.Open())
            {
                if (string.IsNullOrEmpty(value)) return;
                var text = new FormattedText(value.Replace("\r\n", " ").Replace('\r', ' ').Replace('\n', ' '),
                    CultureInfo.CurrentUICulture, FlowDirection.LeftToRight,
                    new Typeface(Look.Font, FontStyles.Normal, weight, FontStretches.Normal),
                    size, color, VisualTreeHelper.GetDpi(this).PixelsPerDip)
                {
                    MaxTextWidth = width,
                    MaxLineCount = 1,
                    Trimming = TextTrimming.CharacterEllipsis,
                    TextAlignment = TextAlignment.Center,
                };
                drawing.DrawText(text, new Point(x - width / 2, baseline - text.Baseline));
            }
        }

        protected override AutomationPeer OnCreateAutomationPeer() => new ImagePeer(this);

        sealed class ImagePeer : FrameworkElementAutomationPeer
        {
            public ImagePeer(SetupPicture owner) : base(owner) { }
            protected override AutomationControlType GetAutomationControlTypeCore() => AutomationControlType.Image;
            protected override string GetClassNameCore() => "Image";
        }

        static Geometry Outline(double x, double y, double w, double h, double r) =>
            new RectangleGeometry(new Rect(x, y, w, h), r, r);
        static Geometry Circle(double x, double r) => new EllipseGeometry(new Point(x, 152), r, r);
        static Geometry Line(double x, double end, double y) => new LineGeometry(new Point(x, y), new Point(end, y));

        static Geometry Hdmi(double x, double turn, out LineSegment end)
        {
            end = new LineSegment(new Point(x + turn, 50), true) { IsSmoothJoin = true };
            var wire = new PathFigure { StartPoint = new Point(x, 122), IsFilled = false };
            wire.Segments.Add(new LineSegment(new Point(x, 72), true) { IsSmoothJoin = true });
            wire.Segments.Add(new QuadraticBezierSegment(new Point(x, 50), new Point(x + turn, 50), true) { IsSmoothJoin = true });
            wire.Segments.Add(end);
            return new PathGeometry(new[] { wire });
        }

        static GeometryDrawing Shape(Geometry geometry, Brush fill = null, Pen pen = null) =>
            new GeometryDrawing(fill, pen, geometry);

        static DrawingGroup Layer(DrawingGroup parent, Drawing child = null)
        {
            var group = new DrawingGroup();
            if (child != null) group.Children.Add(child);
            parent.Children.Add(group);
            return group;
        }

        static Pen RoundPen(Brush brush) => new Pen(brush, Stroke)
        {
            StartLineCap = PenLineCap.Round, EndLineCap = PenLineCap.Round, DashCap = PenLineCap.Round,
        };

        static double Faint(bool visible) => visible ? 1 : 0.3;

        static void Fade(DrawingGroup layer, double opacity, bool animate)
        {
            var property = DrawingGroup.OpacityProperty;
            if (animate && (double)layer.GetAnimationBaseValue(property) == opacity) return;

            var current = layer.Opacity;
            layer.BeginAnimation(property, null);
            layer.Opacity = opacity;
            if (!animate || current == opacity) return;

            var fade = new DoubleAnimationUsingKeyFrames { FillBehavior = FillBehavior.Stop };
            fade.KeyFrames.Add(new LinearDoubleKeyFrame(current, KeyTime.FromTimeSpan(TimeSpan.Zero)));
            fade.KeyFrames.Add(new SplineDoubleKeyFrame(opacity, KeyTime.FromTimeSpan(TimeSpan.FromSeconds(0.25)),
                new KeySpline(0, 0, 0.58, 1)));
            layer.BeginAnimation(property, fade);
        }

        static readonly KeySpline ease = new KeySpline(0, 0, 0.58, 1);

        /// Moves a point, box or number of a shape from where it is now.
        static void Glide(Animatable shape, DependencyProperty property, object to, bool animate)
        {
            if (animate && shape.GetAnimationBaseValue(property).Equals(to)) return;
            var from = shape.GetValue(property);
            shape.BeginAnimation(property, null);
            shape.SetValue(property, to);
            if (!animate || from.Equals(to)) return;

            AnimationTimeline Steps(AnimationTimeline steps, IKeyFrame start, IKeyFrame end)
            {
                (start.Value, start.KeyTime) = (from, KeyTime.FromTimeSpan(TimeSpan.Zero));
                (end.Value, end.KeyTime) = (to, KeyTime.FromTimeSpan(TimeSpan.FromSeconds(0.25)));
                var frames = ((IKeyFrameAnimation)steps).KeyFrames;
                frames.Add(start);
                frames.Add(end);
                steps.FillBehavior = FillBehavior.Stop;
                return steps;
            }
            shape.BeginAnimation(property, to switch
            {
                Rect _ => Steps(new RectAnimationUsingKeyFrames(), new LinearRectKeyFrame(), new SplineRectKeyFrame { KeySpline = ease }),
                Point _ => Steps(new PointAnimationUsingKeyFrames(), new LinearPointKeyFrame(), new SplinePointKeyFrame { KeySpline = ease }),
                _ => Steps(new DoubleAnimationUsingKeyFrames(), new LinearDoubleKeyFrame(), new SplineDoubleKeyFrame { KeySpline = ease }),
            });
        }

        delegate void Writer(DrawingGroup layer, string value, double x, double baseline, double width, double size, FontWeight weight, Brush color);

        /// A TV or monitor. It is drawn around x = 0 and moved into place.
        sealed class Display
        {
            readonly DrawingGroup group, fill, label;
            readonly RectangleGeometry box = new RectangleGeometry(new Rect(-85, 5, 170, 96), 15, 15);
            readonly TranslateTransform place = new TranslateTransform();
            string text = "";
            double width, size, baseline;

            public Display(DrawingGroup parent)
            {
                group = Layer(parent);
                group.Transform = place;
                fill = Layer(group, Shape(box, SetupLook.Blue));
                group.Children.Add(Shape(box, pen: new Pen(SetupLook.Ink, Stroke)));
                group.Children.Add(Shape(Line(-24, 24, 110), pen: RoundPen(SetupLook.Ink)));
                label = Layer(group);
            }

            public void Show(string text, double x, double top, double width, double size, double baseline, double opacity, bool lit, bool animate)
            {
                (this.text, this.width, this.size, this.baseline) = (text, width, size, baseline);
                Glide(place, TranslateTransform.XProperty, x, animate);
                Glide(box, RectangleGeometry.RectProperty, new Rect(-width / 2, top, width, 101 - top), animate);
                Fade(group, opacity, animate);
                Fade(fill, lit ? 0.2 : 0, animate);
            }

            public void Draw(Writer write) => write(label, text, 0, baseline, width - 24, size, SetupLook.Strong, SetupLook.Ink);
        }

        /// The whole cable dims together, over its solid and dashed strokes.
        sealed class Cable
        {
            readonly DrawingGroup group, dashed, ink, blue;
            readonly LineSegment end;

            /// From a computer up to the side of a screen.
            public Cable(DrawingGroup parent, double x, double turn) : this(parent, Hdmi(x, turn, out var end)) => this.end = end;

            public void Reach(double x, bool animate) => Glide(end, LineSegment.PointProperty, new Point(x, 50), animate);

            public Cable(DrawingGroup parent, Geometry path)
            {
                group = Layer(parent);
                var dots = RoundPen(SetupLook.Ink);
                // Like CSS, round caps add one stroke width to each dash and take it from the gap.
                dots.DashStyle = new DashStyle(new[] { 1 / Stroke, 8 / Stroke }, 0);
                dashed = Layer(group, Shape(path, pen: dots));
                ink = Layer(group, Shape(path, pen: RoundPen(SetupLook.Ink)));
                blue = Layer(group, Shape(path, pen: RoundPen(SetupLook.Blue)));
            }

            public void Show(bool solid, bool lit, bool visible, bool animate)
            {
                Fade(group, Faint(visible), animate);
                Fade(dashed, solid ? 0 : 1, animate);
                Fade(ink, solid && !lit ? 1 : 0, animate);
                Fade(blue, solid && lit ? 1 : 0, animate);
            }
        }

        /// A screen counts as ready only once its input is saved.
        readonly struct Scene
        {
            public readonly bool Wired, LitTv, TvVisible, Peer, PeerSolid, PeerCable, Hub, HubVisible,
                Away, TvOnPeer, Learning, Badge;
            /// An ordinary monitor is drawn smaller than a TV.
            public readonly bool Monitor;
            /// Two screens side by side, also when there are more.
            public readonly bool Split;

            public Scene(SetupView view, (bool Tv, string Name)[] found)
            {
                var step = view.Step;
                var stage = step switch
                {
                    Step.Welcome or Step.Check => 9,
                    Step.TvSearch or Step.TvFound or Step.TvAllow or Step.TvNone or Step.Join => 0,
                    Step.Hdmi or Step.HdmiPick or Step.HdmiTry
                        or Step.MonitorAllow or Step.MonitorInput or Step.MonitorPick or Step.MonitorSilent => 1,
                    Step.Learn or Step.Learned or Step.LearnNone or Step.LearnTrace => 2,
                    Step.Code => 3,
                };
                var all = step == Step.Welcome;
                var checking = step == Step.Check;
                var choosing = step == Step.TvFound;
                var asking = view.AsksMonitor;
                var ready = !all && stage >= 2 ? view.Screens : Array.Empty<ScreenInfo>();
                var count = choosing ? found.Length : ready.Length;
                Split = count >= 2;
                Monitor = asking || choosing && count == 1 && !found[0].Tv || ready.Length == 1 && !ready[0].IsTv;
                var tv = all || stage == 1 || ready.Length > 0 || (choosing ? count > 0 : stage == 0 && step != Step.Join);
                TvVisible = tv && step != Step.TvNone && step != Step.MonitorAllow && step != Step.MonitorSilent;
                Wired = asking ? step == Step.MonitorInput : all || stage == 1 || ready.Length > 0;
                LitTv = Wired && step != Step.HdmiPick;
                Hub = all || stage >= 2 && (view.Done.Hub || stage == 2) || view.Joined && stage >= 1 && view.Done.Hub;
                HubVisible = Hub && step != Step.LearnNone;
                Peer = all || step == Step.Join || step == Step.Learn || step == Step.Learned || step == Step.Code
                    || checking && view.Done.Peer || view.Joined;
                PeerSolid = Peer && step != Step.Code;
                PeerCable = !asking && (all || Split && checking || view.Done.Peer && ready.Length > 0 || view.Joined && stage >= 1);
                Away = view.Side == SetupSide.Away || view.Side != SetupSide.Here && view.Presses % 2 == 1;
                TvOnPeer = checking && Wired && view.Done.Hub && view.Done.Peer && Away;
                Badge = step == Step.MonitorInput
                    || Wired && !all && !Monitor && !Split && step != Step.HdmiPick && view.Input.HasValue;
                Learning = step == Step.Learn;
            }
        }
    }
}
