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
        readonly DrawingGroup tv, tvFill, tvLabel, hereLabel, other, otherSolid, otherDashes,
            otherDimLabel, otherInkLabel, hub, hubFill, badge, badgeLabel;
        readonly Cable hdmiHere, hdmiOther, usbHere, usbOther;
        readonly Spring lamp;
        readonly bool sample;
        bool drawn;
        string hereText, otherText, tvText, badgeText;

        public SetupPicture(SetupView view, bool sample = false)
        {
            this.sample = sample;
            Width = 464;
            Height = 200;
            IsHitTestVisible = false;

            hdmiHere = new Cable(picture, Hdmi(66, 146, 22));
            hdmiOther = new Cable(picture, Hdmi(398, 318, -22));
            usbHere = new Cable(picture, Line(120, 192, 152));
            usbOther = new Cable(picture, Line(344, 272, 152));

            var ink = new Pen(SetupLook.Ink, Stroke);
            var screen = Outline(147, 5, 170, 96, 15);
            tv = Layer(picture);
            tvFill = Layer(tv, Shape(screen, SetupLook.Blue));
            tv.Children.Add(Shape(screen, pen: ink));
            tv.Children.Add(Shape(Line(208, 256, 110), pen: RoundPen(SetupLook.Ink)));
            tvLabel = Layer(tv);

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

            badge = Layer(picture, Shape(Outline(30, 76, 72, 26, 13), SetupLook.Main));
            badgeLabel = Layer(badge);
            Update(view);
        }

        /// Retargets the existing layers so a quick change can interrupt a fade.
        public void Update(SetupView view)
        {
            var scene = new Scene(view);
            var animate = drawn && !sample && !Look.Still;
            hdmiHere.Show(scene.LitTv, scene.LitTv && !scene.TvOnPeer, scene.Wired, animate);
            hdmiOther.Show(scene.PeerCable, scene.TvOnPeer, scene.PeerCable, animate);
            usbHere.Show(true, scene.Hub && !scene.Away, scene.HubVisible, animate);
            usbOther.Show(true, scene.Hub && scene.Away, scene.Hub && scene.Peer, animate);

            Fade(tv, Faint(scene.TvVisible), animate);
            Fade(tvFill, scene.LitTv ? 0.2 : 0, animate);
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
            var onTv = scene.TvOnPeer ? otherText : scene.Wired ? hereText : "";
            tvText = view.Step switch
            {
                Step.TvSearch => T("Looking…", "正在找…"),
                Step.TvFound => view.TvName,
                Step.TvAllow => T("Allow?", "允许吗？"),
                Step.TvNone or Step.HdmiPick => "?",
                Step.Hdmi or Step.HdmiTry => view.HdmiName,
                Step.Join => "",
                Step.Welcome or Step.Learn or Step.Learned or Step.LearnNone or Step.LearnTrace or Step.Code or Step.Check => onTv,
            };
            badgeText = view.HdmiName;
            AutomationProperties.SetName(this, T("How the TV, both computers and the hub are connected", "电视、两台电脑和 Hub 的连接图"));
            drawn = true;
            InvalidateVisual();
        }

        protected override void OnRender(DrawingContext drawing)
        {
            Label(tvLabel, tvText, 232, 59, 146, 17, SetupLook.Strong, SetupLook.Ink);
            Label(hereLabel, hereText, 66, 157, 88, 15, FontWeights.Medium, SetupLook.Ink);
            Label(otherDimLabel, otherText, 398, 157, 88, 15, FontWeights.Medium, SetupLook.Dim);
            Label(otherInkLabel, otherText, 398, 157, 88, 15, FontWeights.Medium, SetupLook.Ink);
            Label(badgeLabel, badgeText, 66, 94, 70, 13, SetupLook.Strong, SetupLook.OnMain);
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

        static Geometry Hdmi(double x, double end, double turn)
        {
            var path = new StreamGeometry();
            using (var wire = path.Open())
            {
                wire.BeginFigure(new Point(x, 122), false, false);
                wire.LineTo(new Point(x, 72), true, true);
                wire.QuadraticBezierTo(new Point(x, 50), new Point(x + turn, 50), true, true);
                wire.LineTo(new Point(end, 50), true, true);
            }
            return path;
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

        /// The whole cable dims together, over its solid and dashed strokes.
        sealed class Cable
        {
            readonly DrawingGroup group, dashed, ink, blue;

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

        [Flags]
        enum Parts
        {
            None = 0, All = 1, Checking = 2, DimTv = 4, Joining = 8, Peer = 16,
            Picking = 32, Learning = 64, DimHub = 128, DashedPeer = 256,
        }

        /// The TV counts as ready only once its input is saved.
        readonly struct Scene
        {
            public readonly bool Wired, LitTv, TvVisible, Peer, PeerSolid, PeerCable, Hub, HubVisible,
                Away, TvOnPeer, Learning, Badge;

            public Scene(SetupView view)
            {
                var (stage, parts) = view.Step switch
                {
                    Step.Welcome => (9, Parts.All),
                    Step.Check => (9, Parts.Checking),
                    Step.TvSearch or Step.TvFound or Step.TvAllow => (0, Parts.None),
                    Step.TvNone => (0, Parts.DimTv),
                    Step.Join => (0, Parts.Joining | Parts.Peer),
                    Step.Hdmi or Step.HdmiTry => (1, Parts.None),
                    Step.HdmiPick => (1, Parts.Picking),
                    Step.Learn => (2, Parts.Learning | Parts.Peer),
                    Step.Learned => (2, Parts.Peer),
                    Step.LearnTrace => (2, Parts.None),
                    Step.LearnNone => (2, Parts.DimHub),
                    Step.Code => (3, Parts.Peer | Parts.DashedPeer),
                };
                bool Has(Parts part) => (parts & part) != 0;
                var all = Has(Parts.All);
                var checking = Has(Parts.Checking);
                var picking = Has(Parts.Picking);
                var tv = all || stage == 1 || stage > 1 && view.Done.Tv || stage == 0 && !Has(Parts.Joining);
                TvVisible = tv && !Has(Parts.DimTv);
                Wired = all || stage == 1 || stage > 1 && view.Done.Tv && view.Done.Input;
                LitTv = Wired && !picking;
                Hub = all || stage >= 2 && (view.Done.Hub || stage == 2) || view.Joined && stage >= 1 && view.Done.Hub;
                HubVisible = Hub && !Has(Parts.DimHub);
                Peer = all || Has(Parts.Peer) || checking && view.Done.Peer || view.Joined;
                PeerSolid = Peer && !Has(Parts.DashedPeer);
                PeerCable = all || checking && view.Done.Peer && tv || view.Joined && stage >= 1;
                Away = view.Side == SetupSide.Away || view.Side != SetupSide.Here && view.Presses % 2 == 1;
                TvOnPeer = checking && Wired && view.Done.Hub && view.Done.Peer && Away;
                Badge = Wired && !all && !picking && view.Input.HasValue;
                Learning = Has(Parts.Learning);
            }
        }
    }
}
