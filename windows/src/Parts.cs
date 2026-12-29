using System;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Threading;

namespace HubClip
{
    /// Rounded menus in the app's colours.
    static class Menus
    {
        static readonly ControlTemplate item = (ControlTemplate)Look.Parse(@"
<ControlTemplate TargetType='MenuItem'>
  <Border CornerRadius='9' Padding='14,7,28,8' Background='Transparent'>
    <Grid>
      <Border x:Name='On' CornerRadius='9' Margin='-14,-7,-28,-8' Background='{TemplateBinding BorderBrush}' Opacity='0'/>
      <ContentPresenter ContentSource='Header'/>
    </Grid>
  </Border>
  <ControlTemplate.Triggers><Trigger Property='IsHighlighted' Value='True'><Setter TargetName='On' Property='Opacity' Value='1'/></Trigger></ControlTemplate.Triggers>
</ControlTemplate>");
        static readonly ControlTemplate frame = (ControlTemplate)Look.Parse(@"
<ControlTemplate TargetType='ContextMenu'>
  <Border Margin='12' CornerRadius='14' Padding='5' Background='{TemplateBinding Background}' BorderBrush='{TemplateBinding BorderBrush}' BorderThickness='1'>
    <Border.Effect><DropShadowEffect BlurRadius='14' ShadowDepth='3' Direction='270' Opacity='0.28'/></Border.Effect>
    <ItemsPresenter/>
  </Border>
</ControlTemplate>");

        public static ContextMenu New() => new ContextMenu
        {
            Template = frame,
            Background = Look.Card,
            BorderBrush = Look.Ink(0.12),
            FontFamily = Look.Font,
            HasDropShadow = false,
        };

        /// `glyph` is from the system's icon font.
        public static MenuItem Item(string text, Action click, string glyph = null)
        {
            object header = text;
            if (glyph != null)
            {
                var icon = Look.Text(glyph, 14);
                icon.FontFamily = Look.Icons;
                icon.Margin = new Thickness(-2, 0, 10, 0);
                var both = new StackPanel { Orientation = Orientation.Horizontal };
                both.Children.Add(icon);
                both.Children.Add(Look.Text(text, 13));
                header = both;
            }
            var i = new MenuItem { Header = header, Template = item, Foreground = Look.Ink(), BorderBrush = Look.Ink(0.1), FontSize = 13 };
            AutomationProperties.SetName(i, text);
            i.Click += (s, e) => click();
            return i;
        }
    }

    /// A short line near the top of the screen that takes neither clicks nor keys.
    sealed class Notice : Window
    {
        static Notice current;

        public static void Show(string text)
        {
            current?.Close();
            current = new Notice(text);
            current.Show();
        }

        Notice(string text)
        {
            WindowStyle = WindowStyle.None;
            AllowsTransparency = true;
            Background = Brushes.Transparent;
            ShowActivated = false;
            ShowInTaskbar = false;
            Topmost = true;
            FontFamily = Look.Font;
            SizeToContent = SizeToContent.WidthAndHeight;
            var label = Look.Text(text);
            label.FontWeight = FontWeights.Medium;
            label.TextWrapping = TextWrapping.Wrap;
            Content = new Border
            {
                Margin = new Thickness(16),
                Padding = new Thickness(18, 9, 18, 11),
                CornerRadius = new CornerRadius(20),
                Background = Look.Card,
                BorderBrush = Look.Ink(0.12),
                BorderThickness = new Thickness(1),
                MaxWidth = 560,
                Child = label,
                Effect = new DropShadowEffect { BlurRadius = 16, ShadowDepth = 3, Direction = 270, Opacity = 0.28 },
            };
            Loaded += (s, e) =>
            {
                Left = SystemParameters.WorkArea.Left + (SystemParameters.WorkArea.Width - ActualWidth) / 2;
                Top = SystemParameters.WorkArea.Top + 8;
            };
            var timer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(2.5) };
            timer.Tick += (s, e) => { timer.Stop(); Close(); };
            timer.Start();
        }

        protected override void OnSourceInitialized(EventArgs e)
        {
            base.OnSourceInitialized(e);
            Native.PassThrough(new WindowInteropHelper(this).Handle);
        }
    }
}
