using System;
using System.ComponentModel;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Data;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Shapes;
using static HubClip.Words;

namespace HubClip
{
    /// The shapes and text stay shared between the live wizard and its pictures.
    static class SetupControls
    {
        public enum Pill { Main, Quiet, Normal, Small }
        public enum Mark { Connected, Ready, Missing, Off }

        static readonly ControlTemplate buttonTemplate = (ControlTemplate)Look.Parse(
            "<ControlTemplate TargetType='ButtonBase'><ContentPresenter /></ControlTemplate>");
        static readonly ControlTemplate fieldTemplate = (ControlTemplate)Look.Parse(
            "<ControlTemplate TargetType='TextBox'><Border Background='Transparent'><ScrollViewer x:Name='PART_ContentHost' " +
            "Focusable='False' VerticalAlignment='Center' HorizontalScrollBarVisibility='Hidden' " +
            "VerticalScrollBarVisibility='Hidden' /></Border></ControlTemplate>");

        public static readonly DependencyProperty KeyboardProperty = DependencyProperty.RegisterAttached(
            "Keyboard", typeof(bool), typeof(SetupControls), new FrameworkPropertyMetadata(false, FrameworkPropertyMetadataOptions.Inherits));

        static readonly DependencyProperty PressProperty = DependencyProperty.RegisterAttached(
            "Press", typeof(bool), typeof(SetupControls), new PropertyMetadata(false, (d, e) =>
            {
                var button = (ButtonBase)d;
                var spring = (Spring)button.GetValue(SpringProperty);
                spring.To(button.IsPressed && !Look.Still ? 0.95 : 1);
            }));

        static readonly DependencyProperty SpringProperty = DependencyProperty.RegisterAttached(
            "Spring", typeof(Spring), typeof(SetupControls));

        public static Grid Wrap(Control control, double radius)
        {
            control.FocusVisualStyle = null;
            control.IsTabStop = true;
            var outer = new Grid();
            outer.Children.Add(control);
            var ring = Plate(radius + 4, null);
            ring.IsHitTestVisible = false;
            ring.BorderBrush = SetupLook.Blue;
            ring.BorderThickness = new Thickness(2);
            ring.Margin = new Thickness(-4);
            var style = new Style(typeof(Border));
            style.Setters.Add(new Setter(UIElement.VisibilityProperty, Visibility.Collapsed));
            var focused = new MultiDataTrigger();
            focused.Conditions.Add(new Condition(new Binding(nameof(UIElement.IsKeyboardFocused)) { Source = control }, true));
            focused.Conditions.Add(new Condition(new Binding { Path = new PropertyPath("(0)", KeyboardProperty), Source = control }, true));
            focused.Setters.Add(new Setter(UIElement.VisibilityProperty, Visibility.Visible));
            style.Triggers.Add(focused);
            ring.Style = style;
            outer.Children.Add(ring);
            return outer;
        }

        public static TextBlock Heading()
        {
            var heading = new PageHeading
            {
                FontFamily = Look.Font, Foreground = SetupLook.Ink, FontSize = 25, FontWeight = SetupLook.Strong,
                LineHeight = 34, LineStackingStrategy = LineStackingStrategy.BlockLineHeight, TextWrapping = TextWrapping.Wrap,
            };
            // Framework 4.8.1 exposes HeadingLevel. On 4.8 the peer still identifies the heading as a header.
            const string propertyName = "HeadingLevelProperty";
            if (typeof(AutomationProperties).GetField(propertyName)?.GetValue(null) is DependencyProperty level)
                heading.SetValue(level, Enum.Parse(level.PropertyType, "Level1"));
            return heading;
        }

        sealed class PageHeading : TextBlock
        {
            protected override AutomationPeer OnCreateAutomationPeer() => new HeadingPeer(this);
        }

        sealed class HeadingPeer : TextBlockAutomationPeer
        {
            public HeadingPeer(TextBlock owner) : base(owner) { }
            protected override AutomationControlType GetAutomationControlTypeCore() => AutomationControlType.Header;
        }

        public static Border Plate(double radius, Brush fill, UIElement content = null) => new Border
        {
            CornerRadius = new CornerRadius(radius), Background = fill, Child = content,
        };

        public static Button Button(string name, Border face, Action click, bool sample, bool quiet = false)
        {
            var button = new Button();
            Dress(button, name, face, sample, quiet);
            button.Click += (s, e) => click();
            return button;
        }

        static void Dress(ButtonBase button, string name, Border face, bool sample, bool quiet = false)
        {
            button.Template = buttonTemplate;
            button.Cursor = Cursors.Hand;
            button.HorizontalContentAlignment = HorizontalAlignment.Stretch;
            button.VerticalContentAlignment = VerticalAlignment.Stretch;
            button.Content = face;
            AutomationProperties.SetName(button, name);
            button.IsEnabledChanged += (s, e) => button.Opacity = button.IsEnabled ? 1 : 0.55;

            if (sample) return;
            face.RenderTransformOrigin = new Point(0.5, 0.5);
            var scale = new ScaleTransform(1, 1);
            face.RenderTransform = scale;
            var spring = new Spring(1, 0.26, 0.4, v => scale.ScaleX = scale.ScaleY = v);
            button.SetValue(SpringProperty, spring);
            BindingOperations.SetBinding(button, PressProperty, new Binding(nameof(ButtonBase.IsPressed)) { Source = button });
            button.Unloaded += (s, e) => spring.Jump(1);

            Border hover = null;
            if (quiet)
            {
                hover = Plate(face.CornerRadius.TopLeft, SetupLook.Softer);
                hover.IsHitTestVisible = false;
                var layers = new Grid();
                var label = face.Child;
                face.Child = layers;
                layers.Children.Add(hover);
                layers.Children.Add(label);
                hover.Opacity = 0;
            }
            void Hover()
            {
                if (hover == null) return;
                var opacity = button.IsMouseOver ? 1.0 : 0.0;
                hover.BeginAnimation(UIElement.OpacityProperty, Look.Still ? null
                    : new DoubleAnimation(hover.Opacity, opacity, TimeSpan.FromSeconds(0.16))
                    {
                        EasingFunction = new QuadraticEase(), FillBehavior = FillBehavior.Stop,
                    });
                hover.Opacity = opacity;
            }
            if (quiet)
            {
                button.MouseEnter += (s, e) => Hover();
                button.MouseLeave += (s, e) => Hover();
            }
            FollowMotion(button, () =>
            {
                if (!Look.Still) return;
                spring.Jump(1);
                Hover();
            });
        }

        public static Button Capsule(string name, Action click, bool sample, Pill kind = Pill.Normal)
        {
            var small = kind == Pill.Small;
            var quiet = kind == Pill.Quiet;
            var main = kind == Pill.Main;
            var text = SetupLook.Text(name, small ? 14 : 15, small ? 21 : 24,
                main ? SetupLook.Strong : quiet ? FontWeights.Normal : FontWeights.Medium,
                false, main ? SetupLook.OnMain : quiet ? SetupLook.Dim : SetupLook.Ink);
            text.VerticalAlignment = VerticalAlignment.Center;
            var face = Plate(small ? 17 : 22, quiet ? Brushes.Transparent : main ? SetupLook.Main : SetupLook.Soft, text);
            var inset = small ? 15 : quiet ? 12 : 22;
            // Quiet pills put padding on their label so the hover covers the whole face.
            text.Padding = new Thickness(inset, 0, inset, 0);
            face.Height = small ? 34 : 44;
            return Button(name, face, click, sample, quiet);
        }

        public static void Rename(Button button, string name)
        {
            var face = (Border)button.Content;
            var label = face.Child is Grid layers ? (TextBlock)layers.Children[1] : (TextBlock)face.Child;
            label.Text = name ?? "";
            AutomationProperties.SetName(button, name ?? "");
        }

        public static Button Close(Action close, bool sample)
        {
            var cross = new Path
            {
                Data = Geometry.Parse("M1,1 L10,10 M10,1 L1,10"), Stroke = SetupLook.Ink, StrokeThickness = 1.6,
                StrokeStartLineCap = PenLineCap.Round, StrokeEndLineCap = PenLineCap.Round,
                Width = 11, Height = 11, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center,
            };
            var face = Plate(16, Brushes.Transparent, cross);
            face.Width = face.Height = 32;
            return Button(T("Close", "关闭"), face, close, sample, true);
        }

        public static Grid Card(string title, string subtitle, bool main, Action click, bool sample)
        {
            var lines = new StackPanel();
            lines.Children.Add(SetupLook.Text(title, 16, 24, SetupLook.Strong, foreground: main ? SetupLook.OnMain : SetupLook.Ink));
            var detail = SetupLook.Text(subtitle, 14, 21, FontWeights.Normal, foreground: main ? SetupLook.OnMain : SetupLook.Dim);
            detail.Margin = new Thickness(0, 2, 0, 0);
            lines.Children.Add(detail);
            var face = Plate(20, main ? SetupLook.Main : SetupLook.Soft, lines);
            face.Padding = new Thickness(20, 15, 20, 15);
            var button = Button(title, face, click, sample);
            AutomationProperties.SetHelpText(button, subtitle);
            return Wrap(button, 20);
        }

        /// A screen to take or leave, and what shows whether it is taken.
        public static (Grid Card, Action<bool> Show) Choice(string name, string kind, Action click, bool sample, bool tight = false)
        {
            var lines = new StackPanel();
            lines.Children.Add(SetupLook.Text(name, 16, 24, SetupLook.Strong, false));
            lines.Children.Add(SetupLook.Text(kind, 14, 21, FontWeights.Normal, false, SetupLook.Dim));
            var mark = new StatusMark(24) { Margin = new Thickness(12, 0, 0, 0), VerticalAlignment = VerticalAlignment.Center };
            mark.Show(Mark.Connected);
            var row = new DockPanel();
            DockPanel.SetDock(mark, Dock.Right);
            row.Children.Add(mark);
            row.Children.Add(lines);
            var face = Plate(20, SetupLook.Soft, row);
            face.Padding = tight ? new Thickness(20, 8, 20, 8) : new Thickness(20, 12, 20, 12);
            var button = new CheckBox();
            Dress(button, name, face, sample);
            AutomationProperties.SetHelpText(button, kind);
            button.Click += (s, e) => click();
            return (Wrap(button, 20), chosen =>
            {
                button.IsChecked = chosen;
                // Keeps its room when it is gone.
                mark.Opacity = chosen ? 1 : 0;
            });
        }

        public static Border Tile(double height)
        {
            var text = SetupLook.Text("", 16, 24, SetupLook.Strong, false);
            text.HorizontalAlignment = HorizontalAlignment.Center;
            text.VerticalAlignment = VerticalAlignment.Center;
            var face = Plate(20, SetupLook.Soft, text);
            face.Height = height;
            Ring(face);
            return face;
        }

        /// The outline of what comes next lies over the face: a border of its own would shrink the fill.
        static void Ring(Border face)
        {
            var layers = new Grid();
            var content = face.Child;
            face.Child = layers;
            if (content != null) layers.Children.Add(content);
            var ring = Plate(face.CornerRadius.TopLeft, null);
            ring.BorderBrush = SetupLook.Blue;
            ring.BorderThickness = new Thickness(2.5);
            ring.IsHitTestVisible = false;
            layers.Children.Add(ring);
            ShowRing(face, false);
        }

        public static void ShowRing(Border face, bool next)
        {
            var layers = (Grid)face.Child;
            layers.Children[layers.Children.Count - 1].Visibility = next ? Visibility.Visible : Visibility.Collapsed;
        }

        public static void PaintTile(Border face, string label, bool selected, bool next = false)
        {
            var text = (TextBlock)((Grid)face.Child).Children[0];
            text.Text = label;
            text.Foreground = selected ? SetupLook.OnMain : SetupLook.Ink;
            face.Background = selected ? SetupLook.Main : SetupLook.Soft;
            ShowRing(face, next);
        }

        public static RadioButton Port(string name, double height, Action choose, bool sample)
        {
            var button = new RadioButton { GroupName = "SetupInputs" };
            Dress(button, name, Tile(height), sample);
            button.Checked += (s, e) => choose();
            return button;
        }

        public static Grid Field(TextBox box, string name, string hint = null)
        {
            var digit = hint == null;
            box.Template = fieldTemplate;
            box.FontFamily = Look.Font;
            box.FontSize = digit ? 27 : 15;
            box.FontWeight = digit ? SetupLook.Strong : FontWeights.Normal;
            box.Foreground = box.CaretBrush = SetupLook.Ink;
            box.SelectionBrush = SetupLook.Blue;
            box.TextAlignment = digit ? TextAlignment.Center : TextAlignment.Left;
            box.Background = Brushes.Transparent;
            box.AllowDrop = !digit;
            if (digit) InputMethod.SetIsInputMethodEnabled(box, false);
            AutomationProperties.SetName(box, name);

            var inset = digit ? 0 : 18;
            var face = Plate(digit ? 18 : 22, SetupLook.Soft);
            face.Height = digit ? 64 : 44;
            if (digit) Ring(face);
            var outer = Wrap(box, digit ? 18 : 22);
            outer.Height = face.Height;
            outer.Children.Insert(0, face);
            // WPF gives the padding to the field's content itself, which adds 2 on each side.
            box.Padding = new Thickness(Math.Max(0, inset - 2), 0, Math.Max(0, inset - 2), 0);
            if (!digit)
            {
                var prompt = SetupLook.Text(hint, 15, 24, FontWeights.Normal, false, SetupLook.Dim);
                prompt.Margin = new Thickness(inset, 0, inset, 0);
                prompt.VerticalAlignment = VerticalAlignment.Center;
                prompt.IsHitTestVisible = false;
                outer.Children.Insert(2, prompt);
                void ShowHint() => prompt.Visibility = box.Text.Length == 0 ? Visibility.Visible : Visibility.Collapsed;
                box.TextChanged += (s, e) => ShowHint();
                ShowHint();
            }
            box.IsEnabledChanged += (s, e) => outer.Opacity = box.IsEnabled ? 1 : 0.55;
            return outer;
        }

        public static CheckBox Login(string name, Action<bool> set, bool sample)
        {
            var knob = Plate(10, SetupLook.Ink);
            knob.Width = knob.Height = 20;
            knob.HorizontalAlignment = HorizontalAlignment.Left;
            knob.VerticalAlignment = VerticalAlignment.Center;
            var slide = new TranslateTransform(4, 0);
            knob.RenderTransform = slide;
            var track = Plate(14, SetupLook.Soft, knob);
            track.Width = 46;
            track.Height = 28;
            var toggle = new CheckBox();
            Dress(toggle, name, track, sample);
            var spring = new Spring(4, 0.42, 0.38, x => slide.X = x);
            void Paint()
            {
                var on = toggle.IsChecked == true;
                track.Background = on ? SetupLook.Main : SetupLook.Soft;
                knob.Background = on ? SetupLook.OnMain : SetupLook.Ink;
                if (sample || !toggle.IsLoaded) spring.Jump(on ? 22 : 4);
                else spring.To(on ? 22 : 4);
            }
            toggle.Checked += (s, e) => Paint();
            toggle.Unchecked += (s, e) => Paint();
            toggle.Click += (s, e) => set(toggle.IsChecked == true);
            toggle.Unloaded += (s, e) => spring.Jump(spring.Target);
            if (!sample) FollowMotion(toggle, () => { if (Look.Still) spring.Jump(spring.Target); });
            return toggle;
        }

        public static Ellipse Pulse(bool sample)
        {
            var dot = new Ellipse { Width = 10, Height = 10, Fill = SetupLook.Blue };
            if (sample) return dot;

            void Animate()
            {
                dot.BeginAnimation(UIElement.OpacityProperty, Look.Still || !dot.IsVisible ? null
                    : new DoubleAnimation(1, 0.35, TimeSpan.FromSeconds(0.7))
                    {
                        AutoReverse = true, RepeatBehavior = RepeatBehavior.Forever, EasingFunction = new SineEase { EasingMode = EasingMode.EaseInOut },
                    });
            }
            dot.IsVisibleChanged += (s, e) => Animate();
            dot.Unloaded += (s, e) => dot.BeginAnimation(UIElement.OpacityProperty, null);
            FollowMotion(dot, Animate);
            return dot;
        }

        // Listen only while on screen, so replacing a page leaves no static event handlers behind.
        public static void FollowMotion(FrameworkElement part, Action update)
        {
            void Changed(object s, PropertyChangedEventArgs e)
            {
                if (e.PropertyName == nameof(SystemParameters.ClientAreaAnimation)) update();
            }
            part.Loaded += (s, e) => { SystemParameters.StaticPropertyChanged += Changed; update(); };
            part.Unloaded += (s, e) => SystemParameters.StaticPropertyChanged -= Changed;
        }

        public sealed class StatusMark : FrameworkElement
        {
            Mark? state;
            public StatusMark(double size = 20) { Width = Height = size; }

            public void Show(Mark mark)
            {
                if (state == mark) return;
                state = mark;
                AutomationProperties.SetName(this, mark switch
                {
                    Mark.Connected or Mark.Ready => T("Ready", "正常"),
                    Mark.Missing => T("Not set up", "还没设置"),
                    Mark.Off => T("Off", "没有打开"),
                });
                InvalidateVisual();
            }

            protected override void OnRender(DrawingContext drawing)
            {
                drawing.PushTransform(new ScaleTransform(Width / 24, Height / 24));
                if (state == Mark.Connected || state == Mark.Ready)
                {
                    var connected = state == Mark.Connected;
                    drawing.DrawEllipse(connected ? SetupLook.Main : SetupLook.Blue, null, new Point(12, 12), 12, 12);
                    var pen = new Pen(connected ? SetupLook.OnMain : Brushes.White, connected ? 2.2 : 2.4)
                    {
                        StartLineCap = PenLineCap.Round, EndLineCap = PenLineCap.Round, LineJoin = PenLineJoin.Round,
                    };
                    drawing.DrawGeometry(null, pen, Geometry.Parse("M7,12.4 L10.4,15.8 L17,9"));
                }
                else
                {
                    var pen = new Pen(SetupLook.Dim, 2);
                    if (state == Mark.Missing) pen.DashStyle = new DashStyle(new[] { 2.0, 2.0 }, 0);
                    drawing.DrawEllipse(null, pen, new Point(12, 12), 10.5, 10.5);
                }
                drawing.Pop();
            }

            protected override AutomationPeer OnCreateAutomationPeer() => new MarkPeer(this);
        }

        sealed class MarkPeer : FrameworkElementAutomationPeer
        {
            public MarkPeer(StatusMark owner) : base(owner) { }
            protected override AutomationControlType GetAutomationControlTypeCore() => AutomationControlType.Image;
            protected override string GetClassNameCore() => "Image";
        }
    }
}
