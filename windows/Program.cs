using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Media.Imaging;
using System.Windows.Shapes;
using System.Windows.Shell;
using System.Windows.Threading;
using WinForms = System.Windows.Forms;
using Drawing = System.Drawing;

namespace NMDesktop
{
    internal static class Program
    {
        [DllImport("user32.dll")]
        private static extern bool SetProcessDPIAware();

        [STAThread]
        private static void Main()
        {
            try { SetProcessDPIAware(); } catch { }
            bool created;
            using (var mutex = new Mutex(true, @"Local\NMDesktop.Preview", out created))
            {
                if (!created)
                {
                    MessageBox.Show("NM Desktop 已在运行，请从系统托盘打开。", "NM Desktop", MessageBoxButton.OK, MessageBoxImage.Information);
                    return;
                }
                var app = new Application();
                app.ShutdownMode = ShutdownMode.OnMainWindowClose;
                app.Run(new MainWindow());
            }
        }
    }

    internal static class GlassTheme
    {
        public static Color InkColor, MutedColor, SubtleColor, AccentColor, AccentHoverColor;
        public static Color EmeraldColor, DangerColor, DangerHoverColor;
        public static SolidColorBrush Ink, Muted, Subtle, Accent, AccentHover;
        public static SolidColorBrush Emerald, Danger, DangerHover, PureWhite;
        public static Brush WindowCanvas, GlassSurfaceFill, GlassElevatedFill, GlassHoverFill;
        public static Brush GlassWellFill, GlassTintedFill, SpecularBorder, WellBorder;
        public static Brush AccentSoftBorder, HairlineDivider;
        public static bool DarkMode;

        static GlassTheme() { ApplyTheme(false); }

        public static void ApplyTheme(bool dark)
        {
            DarkMode = dark;
            if (dark)
            {
                InkColor = Color.FromRgb(235, 241, 250);
                MutedColor = Color.FromRgb(164, 178, 200);
                SubtleColor = Color.FromRgb(124, 140, 164);
                AccentColor = Color.FromRgb(72, 158, 255);
                AccentHoverColor = Color.FromRgb(48, 130, 232);
                EmeraldColor = Color.FromRgb(52, 204, 146);
                DangerColor = Color.FromRgb(240, 92, 108);
                DangerHoverColor = Color.FromRgb(214, 70, 88);
            }
            else
            {
                InkColor = Color.FromRgb(20, 28, 43);
                MutedColor = Color.FromRgb(75, 89, 110);
                SubtleColor = Color.FromRgb(120, 134, 155);
                AccentColor = Color.FromRgb(10, 122, 255);
                AccentHoverColor = Color.FromRgb(0, 99, 219);
                EmeraldColor = Color.FromRgb(15, 138, 95);
                DangerColor = Color.FromRgb(201, 53, 69);
                DangerHoverColor = Color.FromRgb(176, 40, 56);
            }
            Ink = Freeze(new SolidColorBrush(InkColor));
            Muted = Freeze(new SolidColorBrush(MutedColor));
            Subtle = Freeze(new SolidColorBrush(SubtleColor));
            Accent = Freeze(new SolidColorBrush(AccentColor));
            AccentHover = Freeze(new SolidColorBrush(AccentHoverColor));
            Emerald = Freeze(new SolidColorBrush(EmeraldColor));
            Danger = Freeze(new SolidColorBrush(DangerColor));
            DangerHover = Freeze(new SolidColorBrush(DangerHoverColor));
            PureWhite = Freeze(new SolidColorBrush(dark ? Color.FromArgb(230, 232, 240, 250) : Colors.White));

            WindowCanvas = Freeze(new LinearGradientBrush(
                dark ? Color.FromArgb(245, 16, 22, 34) : Color.FromArgb(238, 248, 251, 255),
                dark ? Color.FromArgb(245, 24, 32, 48) : Color.FromArgb(232, 237, 243, 251),
                new Point(0, 0), new Point(1, 1)));
            GlassSurfaceFill = Freeze(new LinearGradientBrush(
                dark ? Color.FromArgb(225, 34, 43, 60) : Color.FromArgb(218, 255, 255, 255),
                dark ? Color.FromArgb(185, 24, 31, 46) : Color.FromArgb(166, 255, 255, 255),
                new Point(0, 0), new Point(1, 1)));
            GlassElevatedFill = Freeze(new LinearGradientBrush(
                dark ? Color.FromArgb(235, 44, 54, 74) : Color.FromArgb(245, 255, 255, 255),
                dark ? Color.FromArgb(205, 34, 42, 60) : Color.FromArgb(210, 248, 251, 255),
                new Point(0, 0), new Point(0, 1)));
            GlassHoverFill = Freeze(new LinearGradientBrush(
                dark ? Color.FromArgb(245, 56, 68, 92) : Color.FromArgb(255, 255, 255, 255),
                dark ? Color.FromArgb(235, 44, 54, 76) : Color.FromArgb(236, 244, 249, 255),
                new Point(0, 0), new Point(0, 1)));
            GlassWellFill = Freeze(new SolidColorBrush(dark ? Color.FromArgb(190, 26, 33, 48) : Color.FromArgb(148, 255, 255, 255)));
            GlassTintedFill = Freeze(new LinearGradientBrush(
                dark ? Color.FromArgb(195, 26, 58, 92) : Color.FromArgb(175, 232, 243, 255),
                dark ? Color.FromArgb(165, 24, 44, 78) : Color.FromArgb(135, 242, 248, 255),
                new Point(0, 0), new Point(1, 1)));
            SpecularBorder = Freeze(new LinearGradientBrush(
                dark ? Color.FromArgb(130, 140, 158, 186) : Color.FromArgb(250, 255, 255, 255),
                dark ? Color.FromArgb(70, 90, 110, 140) : Color.FromArgb(130, 198, 210, 226),
                new Point(0, 0), new Point(1, 1)));
            WellBorder = Freeze(new SolidColorBrush(dark ? Color.FromArgb(120, 82, 102, 132) : Color.FromArgb(115, 188, 201, 219)));
            AccentSoftBorder = Freeze(new SolidColorBrush(dark ? Color.FromArgb(140, 72, 158, 255) : Color.FromArgb(110, 10, 122, 255)));
            HairlineDivider = Freeze(new SolidColorBrush(dark ? Color.FromArgb(70, 170, 190, 220) : Color.FromArgb(24, 20, 28, 43)));
        }

        private static T Freeze<T>(T freezable) where T : Freezable
        {
            if (freezable.CanFreeze) freezable.Freeze();
            return freezable;
        }

        public static DropShadowEffect CardShadow()
        {
            var shadow = new DropShadowEffect
            {
                Color = Color.FromRgb(24, 46, 82),
                BlurRadius = 28,
                ShadowDepth = 7,
                Direction = 270,
                Opacity = 0.075
            };
            if (shadow.CanFreeze) shadow.Freeze();
            return shadow;
        }

        public static DropShadowEffect PillShadow(Color tint, double opacity)
        {
            var shadow = new DropShadowEffect
            {
                Color = tint,
                BlurRadius = 18,
                ShadowDepth = 4,
                Direction = 270,
                Opacity = opacity
            };
            if (shadow.CanFreeze) shadow.Freeze();
            return shadow;
        }

        public static FontFamily ResolveArtisticFont(string helperDirectory)
        {
            try
            {
                foreach (var family in Fonts.SystemFontFamilies)
                {
                    if (string.Equals(family.Source, "Yuppy SC", StringComparison.OrdinalIgnoreCase))
                        return new FontFamily("Yuppy SC, 雅痞-简, FZCuYuan-M03, Noto Serif SC, Microsoft YaHei UI");
                    foreach (var name in family.FamilyNames.Values)
                    {
                        if (name != null && (name.IndexOf("雅痞", StringComparison.OrdinalIgnoreCase) >= 0 ||
                                             name.IndexOf("Yuppy", StringComparison.OrdinalIgnoreCase) >= 0))
                            return new FontFamily("Yuppy SC, 雅痞-简, FZCuYuan-M03, Noto Serif SC, Microsoft YaHei UI");
                    }
                }
            }
            catch { }

            try
            {
                Directory.CreateDirectory(helperDirectory);
                string fontPath = System.IO.Path.Combine(helperDirectory, "nmdesk_art.otf");
                if (!File.Exists(fontPath))
                {
                    using (Stream res = Assembly.GetExecutingAssembly().GetManifestResourceStream("Nm.ArtFont"))
                    {
                        if (res != null)
                        {
                            string temp = fontPath + ".tmp";
                            using (var output = new FileStream(temp, FileMode.Create, FileAccess.Write, FileShare.None))
                                res.CopyTo(output);
                            if (!File.Exists(fontPath)) File.Move(temp, fontPath);
                            else File.Delete(temp);
                        }
                    }
                }
                if (File.Exists(fontPath))
                {
                    string folderUri = new Uri(helperDirectory.TrimEnd('\\') + "\\").AbsoluteUri;
                    return new FontFamily(new Uri(folderUri), "./#Yuppy SC, Microsoft YaHei UI");
                }
            }
            catch { }

            return new FontFamily("FZCuYuan-M03, 方正粗圆_GBK, Noto Serif SC, KaiTi, Microsoft YaHei UI");
        }
    }

    internal static class DwmGlass
    {
        [DllImport("dwmapi.dll")]
        private static extern int DwmSetWindowAttribute(IntPtr hwnd, int attr, ref int attrValue, int attrSize);

        [StructLayout(LayoutKind.Sequential)]
        private struct MARGINS
        {
            public int cxLeftWidth;
            public int cxRightWidth;
            public int cyTopHeight;
            public int cyBottomHeight;
        }

        [DllImport("dwmapi.dll")]
        private static extern int DwmExtendFrameIntoClientArea(IntPtr hwnd, ref MARGINS pMarInset);

        public static void Apply(Window window)
        {
            try
            {
                IntPtr hwnd = new WindowInteropHelper(window).Handle;
                if (hwnd == IntPtr.Zero) return;
                HwndSource source = HwndSource.FromHwnd(hwnd);
                if (source != null && source.CompositionTarget != null)
                    source.CompositionTarget.BackgroundColor = Colors.Transparent;

                int lightMode = 0;
                DwmSetWindowAttribute(hwnd, 20, ref lightMode, sizeof(int)); // DWMWA_USE_IMMERSIVE_DARK_MODE = 0
                int round = 2;
                DwmSetWindowAttribute(hwnd, 33, ref round, sizeof(int)); // DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND
                int acrylic = 3;
                int hr = DwmSetWindowAttribute(hwnd, 38, ref acrylic, sizeof(int)); // DWMWA_SYSTEMBACKDROP_TYPE = DWMSBT_TRANSIENTWINDOW
                if (hr != 0)
                {
                    int mica = 2;
                    DwmSetWindowAttribute(hwnd, 38, ref mica, sizeof(int));
                }
                var margins = new MARGINS { cxLeftWidth = -1, cxRightWidth = -1, cyTopHeight = -1, cyBottomHeight = -1 };
                DwmExtendFrameIntoClientArea(hwnd, ref margins);
            }
            catch { }
        }
    }

    internal sealed class GlassButton : Border
    {
        public event RoutedEventHandler Click;
        public bool IsPrimary { get; private set; }
        public bool IsDanger { get; set; }
        private bool hovered;
        private bool pressed;
        private readonly TextBlock titleBlock;
        private readonly TextBlock subtitleBlock;
        private readonly Border glyphTile;
        private readonly TextBlock glyphBlock;

        public string Text
        {
            get { return titleBlock.Text; }
            set { titleBlock.Text = value; }
        }

        public GlassButton(string text, bool primary = false, double radius = 17, double fontSize = 13.5)
        {
            IsPrimary = primary;
            CornerRadius = new CornerRadius(radius);
            BorderThickness = new Thickness(1);
            Padding = new Thickness(primary ? 18 : 13, 0, primary ? 18 : 13, 0);
            Cursor = Cursors.Hand;
            Focusable = true;
            SnapsToDevicePixels = true;

            titleBlock = new TextBlock
            {
                Text = text,
                FontSize = fontSize,
                FontWeight = FontWeights.SemiBold,
                VerticalAlignment = VerticalAlignment.Center,
                HorizontalAlignment = HorizontalAlignment.Center,
                TextTrimming = TextTrimming.CharacterEllipsis
            };
            Typography.SetNumeralAlignment(titleBlock, FontNumeralAlignment.Tabular);
            Child = titleBlock;
            UpdateVisual();
        }

        public GlassButton(string title, string summary, string glyph, Color glyphBg, Color glyphFg)
        {
            IsPrimary = false;
            CornerRadius = new CornerRadius(18);
            BorderThickness = new Thickness(1);
            Padding = new Thickness(12, 8, 12, 8);
            Cursor = Cursors.Hand;
            Focusable = true;
            SnapsToDevicePixels = true;

            var grid = new Grid();
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(38) });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(10) });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

            glyphBlock = new TextBlock
            {
                Text = glyph,
                FontSize = 15,
                FontWeight = FontWeights.Bold,
                Foreground = new SolidColorBrush(glyphFg),
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center
            };
            glyphTile = new Border
            {
                Width = 36,
                Height = 36,
                CornerRadius = new CornerRadius(12),
                Background = new SolidColorBrush(glyphBg),
                BorderBrush = new SolidColorBrush(Color.FromArgb(190, 255, 255, 255)),
                BorderThickness = new Thickness(1),
                VerticalAlignment = VerticalAlignment.Center,
                Child = glyphBlock
            };
            Grid.SetColumn(glyphTile, 0);
            grid.Children.Add(glyphTile);

            var stack = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
            titleBlock = new TextBlock
            {
                Text = title,
                FontSize = 13.5,
                FontWeight = FontWeights.Bold,
                Foreground = GlassTheme.Ink,
                TextTrimming = TextTrimming.CharacterEllipsis
            };
            subtitleBlock = new TextBlock
            {
                Text = summary,
                FontSize = 11.5,
                Foreground = GlassTheme.Muted,
                Margin = new Thickness(0, 1, 0, 0),
                TextTrimming = TextTrimming.CharacterEllipsis
            };
            stack.Children.Add(titleBlock);
            stack.Children.Add(subtitleBlock);
            Grid.SetColumn(stack, 2);
            grid.Children.Add(stack);

            Child = grid;
            UpdateVisual();
        }

        protected override void OnPropertyChanged(DependencyPropertyChangedEventArgs e)
        {
            base.OnPropertyChanged(e);
            if (e.Property == IsEnabledProperty) UpdateVisual();
        }

        protected override void OnMouseEnter(MouseEventArgs e)
        {
            base.OnMouseEnter(e);
            hovered = true;
            UpdateVisual();
        }

        protected override void OnMouseLeave(MouseEventArgs e)
        {
            base.OnMouseLeave(e);
            hovered = false;
            pressed = false;
            UpdateVisual();
        }

        protected override void OnMouseLeftButtonDown(MouseButtonEventArgs e)
        {
            base.OnMouseLeftButtonDown(e);
            if (!IsEnabled) return;
            pressed = true;
            Focus();
            CaptureMouse();
            UpdateVisual();
            e.Handled = true;
        }

        protected override void OnMouseLeftButtonUp(MouseButtonEventArgs e)
        {
            base.OnMouseLeftButtonUp(e);
            bool wasPressed = pressed;
            pressed = false;
            if (IsMouseCaptured) ReleaseMouseCapture();
            UpdateVisual();
            if (wasPressed && IsEnabled && IsMouseOver)
            {
                e.Handled = true;
                InvokeClick();
            }
        }

        protected override void OnKeyDown(KeyEventArgs e)
        {
            base.OnKeyDown(e);
            if (IsEnabled && (e.Key == Key.Enter || e.Key == Key.Space))
            {
                e.Handled = true;
                InvokeClick();
            }
        }

        public void InvokeClick()
        {
            if (!IsEnabled) return;
            var handler = Click;
            if (handler != null) handler(this, new RoutedEventArgs());
        }

        public void RefreshAppearance()
        {
            UpdateVisual();
        }

        private void UpdateVisual()
        {
            Opacity = IsEnabled ? (pressed ? 0.90 : 1.0) : 0.46;
            RenderTransformOrigin = new Point(0.5, 0.5);
            RenderTransform = pressed ? new ScaleTransform(0.985, 0.985) : Transform.Identity;

            if (IsPrimary)
            {
                if (IsDanger)
                {
                    Background = hovered ? GlassTheme.DangerHover : GlassTheme.Danger;
                    BorderBrush = new SolidColorBrush(Color.FromArgb(120, 255, 255, 255));
                    Effect = IsEnabled ? GlassTheme.PillShadow(GlassTheme.DangerColor, 0.24) : null;
                }
                else
                {
                    Background = hovered ? GlassTheme.AccentHover : GlassTheme.Accent;
                    BorderBrush = new SolidColorBrush(Color.FromArgb(130, 255, 255, 255));
                    Effect = IsEnabled ? GlassTheme.PillShadow(GlassTheme.AccentColor, 0.28) : null;
                }
                titleBlock.Foreground = GlassTheme.PureWhite;
            }
            else
            {
                Background = hovered ? GlassTheme.GlassHoverFill : GlassTheme.GlassElevatedFill;
                BorderBrush = hovered ? GlassTheme.AccentSoftBorder : GlassTheme.SpecularBorder;
                Effect = null;
                if (subtitleBlock == null)
                    titleBlock.Foreground = GlassTheme.Ink;
            }
        }
    }

    internal sealed class GlassSwitch : Border
    {
        public event EventHandler CheckedChanged;
        private bool isChecked;
        private readonly Border track;
        private readonly Border thumb;
        private readonly TextBlock labelBlock;

        public bool IsChecked
        {
            get { return isChecked; }
            set
            {
                if (isChecked == value) return;
                isChecked = value;
                UpdateVisual();
                var handler = CheckedChanged;
                if (handler != null) handler(this, EventArgs.Empty);
            }
        }

        public GlassSwitch(string text, bool initial = false)
        {
            isChecked = initial;
            Cursor = Cursors.Hand;
            Focusable = true;
            Background = Brushes.Transparent;

            var row = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
            labelBlock = new TextBlock
            {
                Text = text,
                FontSize = 13,
                FontWeight = FontWeights.SemiBold,
                Foreground = GlassTheme.Ink,
                VerticalAlignment = VerticalAlignment.Center,
                Margin = new Thickness(0, 0, 10, 0)
            };

            thumb = new Border
            {
                Width = 20,
                Height = 20,
                CornerRadius = new CornerRadius(10),
                Background = GlassTheme.PureWhite,
                HorizontalAlignment = HorizontalAlignment.Left,
                Effect = GlassTheme.PillShadow(Color.FromRgb(15, 23, 42), 0.18)
            };

            track = new Border
            {
                Width = 44,
                Height = 26,
                CornerRadius = new CornerRadius(13),
                Padding = new Thickness(2),
                BorderThickness = new Thickness(1),
                BorderBrush = new SolidColorBrush(Color.FromArgb(180, 255, 255, 255)),
                VerticalAlignment = VerticalAlignment.Center,
                Child = thumb
            };

            if (!string.IsNullOrEmpty(text)) row.Children.Add(labelBlock);
            row.Children.Add(track);
            Child = row;
            UpdateVisual();
        }

        protected override void OnPropertyChanged(DependencyPropertyChangedEventArgs e)
        {
            base.OnPropertyChanged(e);
            if (e.Property == IsEnabledProperty) UpdateVisual();
        }

        protected override void OnMouseLeftButtonUp(MouseButtonEventArgs e)
        {
            base.OnMouseLeftButtonUp(e);
            if (!IsEnabled) return;
            IsChecked = !IsChecked;
            e.Handled = true;
        }

        protected override void OnKeyDown(KeyEventArgs e)
        {
            base.OnKeyDown(e);
            if (IsEnabled && (e.Key == Key.Space || e.Key == Key.Enter))
            {
                IsChecked = !IsChecked;
                e.Handled = true;
            }
        }

        private void UpdateVisual()
        {
            Opacity = IsEnabled ? 1.0 : 0.48;
            track.Background = isChecked
                ? GlassTheme.Accent
                : new SolidColorBrush(Color.FromArgb(92, 148, 163, 184));
            thumb.HorizontalAlignment = isChecked ? HorizontalAlignment.Right : HorizontalAlignment.Left;
        }
    }

    internal sealed partial class MainWindow : Window
    {
        private readonly FontFamily artFont;
        private readonly string profileDirectory, helperDirectory, helperPath, identityPath, longPath, preferencesPath;
        private readonly RecentConnections history;
        private readonly WinForms.NotifyIcon tray;
        private readonly WinForms.ContextMenuStrip trayMenu;

        private readonly TextBlock onlineSummary;
        private readonly TextBlock deviceIdLabel;
        private readonly TextBlock sidebarIdLabel;
        private readonly Ellipse railDot;
        private readonly TextBlock knownDeviceLabel;
        private readonly TextBlock receiveStatusLabel;
        private readonly TextBlock longStatusLabel;
        private readonly TextBlock authMethodsLabel;
        private readonly TextBlock hostStatusLabel;
        private readonly TextBlock clientStatusLabel;
        private readonly TextBlock footerLabel;

        private readonly TextBox localCodeField;
        private readonly TextBlock localCodeMask;
        private readonly TextBox partnerTicketField;
        private readonly TextBlock partnerCue;
        private readonly GlassSwitch allowControlSwitch;
        private readonly GlassSwitch clipboardSyncSwitch;
        private readonly GlassSwitch audioSwitch;
        private readonly GlassSwitch manualConfirmSwitch;
        private readonly GlassSwitch trustPairedSwitch;

        private readonly GlassButton shareButton;
        private readonly GlassButton viewTicketButton;
        private readonly GlassButton copyHeaderButton;
        private readonly GlassButton regenerateButton;
        private readonly GlassButton revealButton;
        private readonly GlassButton copyCodeButton;
        private readonly GlassButton copyDeviceIdButton;
        private readonly GlassButton changeLongButton;
        private readonly GlassButton clearLongButton;
        private readonly GlassButton connectButton;
        private readonly GlassButton watchButton;
        private readonly GlassButton latencyButton;
        private readonly GlassButton sendFileButton;
        private readonly GlassButton settingsButton;
        private GlassButton emergencyBtn;

        private readonly ListBox recentList;
        private readonly FrameworkElement recentEmptyState;
        private readonly Dictionary<string, bool> onlineStates = new Dictionary<string, bool>();
        private DispatcherTimer probeTimer;
        private int probing;

        private Process listener, outgoing;
        private string ticket;
        private string deviceNumber;
        private string receiveDirectory;
        private string savedQuality = "auto";
        private string quality = "auto";
        private string savedTheme = "light";
        private string theme = "light";
        private string savedDisplay = "0:0";
        private string display = "0:0";
        private bool? savedAudio;
        private bool? savedManualConfirm;
        private bool? savedTrustPaired;
        private string savedAppPin;
        private string appPin;
        private string savedKeymap = "smart";
        private string keymap = "smart";
        private bool codeRevealed;
        private bool exiting, updatingLong, connecting, startingListener;

        public MainWindow()
            : this(System.IO.Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "NMDesktop"))
        {
        }

        internal MainWindow(string profileDirectory)
        {
            this.profileDirectory = profileDirectory;
            helperDirectory = System.IO.Path.Combine(System.IO.Path.GetTempPath(), "NMDesktop-" + Guid.NewGuid().ToString("N"));
            helperPath = System.IO.Path.Combine(helperDirectory, "nm-session.exe");
            identityPath = System.IO.Path.Combine(profileDirectory, "identity.bin");
            longPath = System.IO.Path.Combine(System.IO.Path.GetDirectoryName(identityPath), "long-code.bin");
            preferencesPath = System.IO.Path.Combine(System.IO.Path.GetDirectoryName(identityPath), "preferences.txt");
            artFont = GlassTheme.ResolveArtisticFont(helperDirectory);

            Title = "NM Desktop";
            Width = 1150;
            Height = 760;
            MinWidth = 1040;
            MinHeight = 700;
            WindowStartupLocation = WindowStartupLocation.CenterScreen;
            FontFamily = artFont;
            FontSize = 14;
            Foreground = GlassTheme.Ink;
            Background = Brushes.Transparent;
            UseLayoutRounding = true;
            TextOptions.SetTextFormattingMode(this, TextFormattingMode.Ideal);
            TextOptions.SetTextRenderingMode(this, TextRenderingMode.ClearType);

            WindowChrome.SetWindowChrome(this, new WindowChrome
            {
                CaptionHeight = 0,
                CornerRadius = new CornerRadius(24),
                GlassFrameThickness = new Thickness(-1),
                ResizeBorderThickness = new Thickness(6),
                UseAeroCaptionButtons = false
            });

            Drawing.Icon exeIcon = null;
            try
            {
                using (Stream iconStream = Assembly.GetExecutingAssembly().GetManifestResourceStream("Nm.Icon"))
                {
                    if (iconStream != null)
                    {
                        var ms = new MemoryStream();
                        iconStream.CopyTo(ms);
                        ms.Position = 0;
                        var decoder = new IconBitmapDecoder(ms, BitmapCreateOptions.PreservePixelFormat, BitmapCacheOption.OnLoad);
                        BitmapFrame best = decoder.Frames[0];
                        foreach (var frame in decoder.Frames)
                            if (frame.PixelWidth > best.PixelWidth) best = frame;
                        Icon = best;
                        ms.Position = 0;
                        exeIcon = new Drawing.Icon(ms, 32, 32);
                    }
                }
            }
            catch { }
            if (exeIcon == null)
            {
                try
                {
                    string asmPath = Assembly.GetExecutingAssembly().Location;
                    exeIcon = Drawing.Icon.ExtractAssociatedIcon(asmPath);
                    if (exeIcon != null && Icon == null)
                    {
                        Icon = Imaging.CreateBitmapSourceFromHIcon(
                            exeIcon.Handle,
                            Int32Rect.Empty,
                            BitmapSizeOptions.FromEmptyOptions());
                    }
                }
                catch { }
            }

            LoadPreferences();
            history = new RecentConnections(System.IO.Path.Combine(System.IO.Path.GetDirectoryName(identityPath), "recent-connections.txt"));

            onlineSummary = MakeText("○ 本机未开放", 13, true, GlassTheme.Muted);
            deviceIdLabel = MakeText("正在读取…", 20, true, GlassTheme.Ink);
            Typography.SetNumeralAlignment(deviceIdLabel, FontNumeralAlignment.Tabular);
            sidebarIdLabel = MakeText("正在读取编号", 12, false, GlassTheme.Muted);
            Typography.SetNumeralAlignment(sidebarIdLabel, FontNumeralAlignment.Tabular);
            railDot = new Ellipse { Width = 9, Height = 9, Fill = new SolidColorBrush(Color.FromRgb(176, 190, 206)), VerticalAlignment = VerticalAlignment.Center };
            knownDeviceLabel = MakeText("暂无连接记录", 13.5, true, GlassTheme.Ink);
            receiveStatusLabel = MakeText(receiveDirectory != null ? "已选接收目录" : "接收已关闭", 13.5, true, receiveDirectory != null ? GlassTheme.Emerald : GlassTheme.Muted);
            longStatusLabel = MakeText("未设置", 13, true, GlassTheme.Muted);
            authMethodsLabel = MakeText("临时验证码", 13.5, true, GlassTheme.Accent);
            hostStatusLabel = MakeText("本机暂未开放连接", 13, true, GlassTheme.Muted);
            clientStatusLabel = MakeText("等待发起跨端连接", 13, true, GlassTheme.Muted);
            footerLabel = MakeText("本机连接未开放", 12.5, false, GlassTheme.Muted);

            allowControlSwitch = new GlassSwitch("允许对方操作本机", false);
            if (savedAllowControl) allowControlSwitch.IsChecked = true;
            allowControlSwitch.CheckedChanged += delegate { SavePreferences(); };

            clipboardSyncSwitch = new GlassSwitch("远控时同步剪贴板", true);
            if (savedClipboardSync.HasValue) clipboardSyncSwitch.IsChecked = savedClipboardSync.Value;
            clipboardSyncSwitch.CheckedChanged += delegate { SavePreferences(); };

            audioSwitch = new GlassSwitch("远控时回传音频", false);
            if (savedAudio.HasValue) audioSwitch.IsChecked = savedAudio.Value;
            audioSwitch.CheckedChanged += delegate { SavePreferences(); };

            manualConfirmSwitch = new GlassSwitch("接入前需本机手动确认", false);
            if (savedManualConfirm.HasValue) manualConfirmSwitch.IsChecked = savedManualConfirm.Value;
            manualConfirmSwitch.CheckedChanged += delegate { SavePreferences(); };

            trustPairedSwitch = new GlassSwitch("信任已配对主控免确认", false);
            if (savedTrustPaired.HasValue) trustPairedSwitch.IsChecked = savedTrustPaired.Value;
            trustPairedSwitch.CheckedChanged += delegate { SavePreferences(); };

            localCodeField = new TextBox
            {
                MaxLength = 32,
                FontFamily = artFont,
                FontSize = 19,
                FontWeight = FontWeights.Bold,
                Foreground = GlassTheme.Accent,
                Background = Brushes.Transparent,
                BorderThickness = new Thickness(0),
                VerticalContentAlignment = VerticalAlignment.Center,
                CaretBrush = GlassTheme.Accent,
                Visibility = Visibility.Collapsed
            };
            Typography.SetNumeralAlignment(localCodeField, FontNumeralAlignment.Tabular);
            localCodeMask = MakeText("••••••••", 19, true, GlassTheme.Muted);
            localCodeMask.VerticalAlignment = VerticalAlignment.Center;
            localCodeMask.Cursor = Cursors.IBeam;

            partnerTicketField = new TextBox
            {
                MaxLength = 8192,
                FontFamily = artFont,
                FontSize = 14,
                Foreground = GlassTheme.Ink,
                Background = Brushes.Transparent,
                BorderThickness = new Thickness(0),
                VerticalContentAlignment = VerticalAlignment.Center,
                CaretBrush = GlassTheme.Accent
            };
            Typography.SetNumeralAlignment(partnerTicketField, FontNumeralAlignment.Tabular);
            partnerCue = MakeText("输入十位设备 ID 或粘贴连接凭据", 13.5, false, GlassTheme.Subtle);
            partnerCue.IsHitTestVisible = false;
            partnerCue.VerticalAlignment = VerticalAlignment.Center;

            shareButton = new GlassButton("允许连接本机", true, 18, 14) { Height = 38, MinWidth = 136 };
            viewTicketButton = new GlassButton("查看票据", false, 14, 12.5) { Height = 30 };
            copyHeaderButton = new GlassButton("连接凭据", false, 16, 13) { Height = 34 };
            regenerateButton = new GlassButton("刷新", false, 13, 12) { Height = 26, Padding = new Thickness(9, 0, 9, 0) };
            revealButton = new GlassButton("显示", false, 13, 12) { Height = 26, Padding = new Thickness(9, 0, 9, 0) };
            copyCodeButton = new GlassButton("复制", false, 13, 12) { Height = 26, Padding = new Thickness(9, 0, 9, 0) };
            copyDeviceIdButton = new GlassButton("复制", false, 13, 12) { Height = 26, Padding = new Thickness(10, 0, 10, 0), IsEnabled = false };
            changeLongButton = new GlassButton("设置", false, 14, 12.5) { Height = 30 };
            clearLongButton = new GlassButton("关闭", false, 14, 12.5) { Height = 30 };
            connectButton = new GlassButton("连接", true, 18, 14) { Height = 38, MinWidth = 86 };

            sendFileButton = new GlassButton("文件传输", "跨端校验直传", "传", Color.FromArgb(215, 224, 245, 236), GlassTheme.EmeraldColor);
            watchButton = new GlassButton("观看模式", "仅看实时画面", "看", Color.FromArgb(215, 225, 239, 255), GlassTheme.AccentColor);
            settingsButton = new GlassButton("连接设置", "配置接收目录", "设", Color.FromArgb(215, 236, 233, 255), Color.FromRgb(86, 67, 178));
            latencyButton = new GlassButton("测试延迟", "检测链路往返", "测", Color.FromArgb(220, 255, 242, 222), Color.FromRgb(165, 98, 16));

            recentList = new ListBox
            {
                Background = Brushes.Transparent,
                BorderThickness = new Thickness(0),
                Padding = new Thickness(0),
                HorizontalContentAlignment = HorizontalAlignment.Stretch
            };
            ScrollViewer.SetHorizontalScrollBarVisibility(recentList, ScrollBarVisibility.Disabled);
            recentEmptyState = BuildEmptyHistory();

            Content = BuildRootShell();
            InitializeFeatures();
            VerifyAppLock();

            localCodeField.Text = NewCode();
            SyncCodeMask();

            localCodeMask.MouseLeftButtonDown += delegate
            {
                if (!codeRevealed) ToggleCodeReveal();
                localCodeField.Focus();
            };
            localCodeField.TextChanged += delegate
            {
                SyncCodeMask();
                copyCodeButton.IsEnabled = ValidCode(localCodeField.Text);
            };
            partnerTicketField.TextChanged += delegate
            {
                partnerCue.Visibility = string.IsNullOrEmpty(partnerTicketField.Text) ? Visibility.Visible : Visibility.Collapsed;
            };
            partnerTicketField.KeyDown += delegate(object s, KeyEventArgs e)
            {
                if (e.Key == Key.Enter)
                {
                    e.Handled = true;
                    Connect("remote");
                }
            };

            shareButton.Click += delegate { if (listener == null) StartListener(); else StopListener(); };
            viewTicketButton.Click += delegate { ShowTicketDialog(); };
            copyHeaderButton.Click += delegate { CopyTicket(); };
            regenerateButton.Click += delegate { if (listener == null) localCodeField.Text = NewCode(); };
            revealButton.Click += delegate { ToggleCodeReveal(); };
            copyCodeButton.Click += delegate
            {
                SetHost(TryCopy(localCodeField.Text) ? "已复制本机临时验证码。" : "无法访问剪贴板，请重试。");
            };
            copyDeviceIdButton.Click += delegate
            {
                SetHost(TryCopy(deviceNumber) ? "已复制本机十位设备 ID。" : "无法访问剪贴板，请重试。");
            };
            changeLongButton.Click += delegate { ManageLongCode(false); };
            clearLongButton.Click += delegate { ManageLongCode(true); };

            connectButton.Click += delegate { Connect("remote"); };
            watchButton.Click += delegate { Connect("watch"); };
            latencyButton.Click += delegate { Connect("ping"); };
            sendFileButton.Click += delegate { Connect("send"); };
            settingsButton.Click += delegate { ShowSettingsDialog(); };

            recentList.MouseDoubleClick += delegate { OpenRecent(); };
            recentList.KeyDown += delegate(object s, KeyEventArgs e)
            {
                if (e.Key == Key.Enter)
                {
                    e.Handled = true;
                    OpenRecent();
                }
            };

            trayMenu = new WinForms.ContextMenuStrip();
            trayMenu.Items.Add("打开 NM Desktop", null, delegate { Ui(ShowWindowFromTray); });
            trayMenu.Items.Add("停止本机连接", null, delegate { Ui(StopListener); });
            trayMenu.Items.Add(new WinForms.ToolStripSeparator());
            trayMenu.Items.Add("退出", null, delegate { Ui(delegate { exiting = true; Close(); }); });
            tray = new WinForms.NotifyIcon
            {
                Text = "NM Desktop",
                Icon = exeIcon ?? Drawing.SystemIcons.Application,
                ContextMenuStrip = trayMenu,
                Visible = true
            };
            tray.DoubleClick += delegate { Ui(ShowWindowFromTray); };

            SourceInitialized += delegate { DwmGlass.Apply(this); };
            StateChanged += delegate
            {
                if (WindowState == WindowState.Minimized) HideToTray();
            };
            Closing += delegate(object s, System.ComponentModel.CancelEventArgs e)
            {
                if (!exiting)
                {
                    e.Cancel = true;
                    HideToTray();
                }
            };
            Closed += delegate
            {
                exiting = true;
                if (probeTimer != null) probeTimer.Stop();
                StopProcess(listener, true);
                StopProcess(outgoing, true, true);
                tray.Visible = false;
                tray.Dispose();
                trayMenu.Dispose();
                try
                {
                    if (File.Exists(helperPath)) File.Delete(helperPath);
                    string fontFile = System.IO.Path.Combine(helperDirectory, "nmdesk_art.otf");
                    if (File.Exists(fontFile)) File.Delete(fontFile);
                    if (Directory.Exists(helperDirectory)) Directory.Delete(helperDirectory, true);
                }
                catch { }
            };
            ContentRendered += async delegate
            {
                try
                {
                    string number = await Task.Run(() => DeviceId.ForCurrentMachine());
                    if (exiting) return;
                    deviceNumber = number;
                    string formatted = FormatDeviceId(number);
                    deviceIdLabel.Text = formatted;
                    sidebarIdLabel.Text = formatted;
                    copyDeviceIdButton.IsEnabled = true;
                }
                catch
                {
                    if (!exiting) deviceIdLabel.Text = "读取失败";
                }
            };

            RefreshHistory();
            probeTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(25) };
            probeTimer.Tick += delegate { StartHistoryProbe(); };
            probeTimer.Start();
            StartHistoryProbe();
            UpdateHostControls();
            UpdateClientControls();
        }

        /// <summary>
        /// Probes recently connected partners for liveness without authentication,
        /// so online hosts are highlighted in bright green even when no long-term
        /// code was remembered.
        /// </summary>
        private void StartHistoryProbe()
        {
            if (exiting || Interlocked.Exchange(ref probing, 1) != 0) return;
            var targets = new List<RecentConnection>(history.Entries);
            if (targets.Count == 0) { Interlocked.Exchange(ref probing, 0); return; }
            Task.Run(delegate
            {
                try
                {
                    ExtractHelper();
                    string listFile = System.IO.Path.Combine(helperDirectory, "probe-targets.txt");
                    using (var writer = new StreamWriter(listFile, false, new UTF8Encoding(false)))
                        foreach (var entry in targets)
                            if (!String.IsNullOrEmpty(entry.Ticket)) writer.WriteLine(entry.Ticket);
                    var info = new ProcessStartInfo(helperPath,
                        "probe " + QuoteArgument(identityPath) + " " + QuoteArgument(listFile))
                    {
                        UseShellExecute = false,
                        CreateNoWindow = true,
                        RedirectStandardOutput = true,
                        StandardOutputEncoding = Encoding.UTF8
                    };
                    var updates = new Dictionary<string, bool>();
                    using (var process = new Process { StartInfo = info })
                    {
                        process.Start();
                        string line;
                        while ((line = process.StandardOutput.ReadLine()) != null)
                        {
                            var parts = line.Split('|');
                            int index;
                            if (parts.Length == 3 && parts[0] == "PROBE" &&
                                int.TryParse(parts[1], out index) && index >= 0 && index < targets.Count)
                                updates[targets[index].Peer] = parts[2] == "ONLINE";
                        }
                        if (!process.WaitForExit(15000)) process.Kill();
                    }
                    if (updates.Count > 0 && !exiting)
                    {
                        Ui(delegate
                        {
                            foreach (var pair in updates) onlineStates[pair.Key] = pair.Value;
                            RefreshHistory();
                        });
                    }
                }
                catch { }
                finally { Interlocked.Exchange(ref probing, 0); }
            });
        }

        private bool savedAllowControl;
        private bool? savedClipboardSync;

        private void LoadPreferences()
        {
            try
            {
                if (!File.Exists(preferencesPath)) return;
                foreach (string line in File.ReadAllLines(preferencesPath, Encoding.UTF8))
                {
                    if (line.StartsWith("receive=", StringComparison.Ordinal))
                    {
                        string dir = line.Substring(8).Trim();
                        if (dir.Length > 0 && Directory.Exists(dir)) receiveDirectory = dir;
                    }
                    else if (line.StartsWith("allow_control=", StringComparison.Ordinal))
                    {
                        savedAllowControl = line.Substring(14).Trim() == "1";
                    }
                    else if (line.StartsWith("clipboard_sync=", StringComparison.Ordinal))
                    {
                        savedClipboardSync = line.Substring(15).Trim() == "1";
                    }
                    else if (line.StartsWith("quality=", StringComparison.Ordinal))
                    {
                        savedQuality = line.Substring(8).Trim();
                    }
                    else if (line.StartsWith("theme=", StringComparison.Ordinal))
                    {
                        savedTheme = line.Substring(6).Trim();
                    }
                    else if (line.StartsWith("display=", StringComparison.Ordinal))
                    {
                        savedDisplay = line.Substring(8).Trim();
                    }
                    else if (line.StartsWith("audio=", StringComparison.Ordinal))
                    {
                        savedAudio = line.Substring(6).Trim() == "1";
                    }
                    else if (line.StartsWith("manual_confirm=", StringComparison.Ordinal))
                    {
                        savedManualConfirm = line.Substring(15).Trim() == "1";
                    }
                    else if (line.StartsWith("trust_paired=", StringComparison.Ordinal))
                    {
                        savedTrustPaired = line.Substring(13).Trim() == "1";
                    }
                    else if (line.StartsWith("app_pin=", StringComparison.Ordinal))
                    {
                        savedAppPin = line.Substring(8).Trim();
                    }
                    else if (line.StartsWith("keymap=", StringComparison.Ordinal))
                    {
                        savedKeymap = line.Substring(7).Trim();
                    }
                }
                quality = IsValidQuality(savedQuality) ? savedQuality : "auto";
                theme = IsValidTheme(savedTheme) ? savedTheme : "light";
                display = savedDisplay;
                appPin = savedAppPin;
                keymap = Array.IndexOf(KeymapKeys, savedKeymap) >= 0 ? savedKeymap : "smart";
                GlassTheme.ApplyTheme(ResolveDarkTheme(theme));
            }
            catch { }
        }

        private void SavePreferences()
        {
            try
            {
                Directory.CreateDirectory(System.IO.Path.GetDirectoryName(preferencesPath));
                var sb = new StringBuilder();
                sb.AppendLine("allow_control=" + (allowControlSwitch.IsChecked ? "1" : "0"));
                sb.AppendLine("clipboard_sync=" + (clipboardSyncSwitch.IsChecked ? "1" : "0"));
                sb.AppendLine("quality=" + (IsValidQuality(quality) ? quality : "auto"));
                sb.AppendLine("theme=" + (IsValidTheme(theme) ? theme : "light"));
                sb.AppendLine("display=" + (display ?? "0:0"));
                sb.AppendLine("audio=" + (audioSwitch.IsChecked ? "1" : "0"));
                sb.AppendLine("manual_confirm=" + (manualConfirmSwitch.IsChecked ? "1" : "0"));
                sb.AppendLine("trust_paired=" + (trustPairedSwitch.IsChecked ? "1" : "0"));
                sb.AppendLine("app_pin=" + (appPin ?? ""));
                sb.AppendLine("keymap=" + (Array.IndexOf(KeymapKeys, keymap) >= 0 ? keymap : "smart"));
                sb.AppendLine("receive=" + (receiveDirectory ?? ""));
                File.WriteAllText(preferencesPath, sb.ToString(), Encoding.UTF8);
            }
            catch { }
        }

        private static readonly string[] QualityKeys = { "auto", "original", "ultra", "high", "balanced", "smooth", "eco" };
        private static readonly string[] QualityNames = { "智能自动", "原画", "超清", "高清", "均衡", "流畅", "省流" };

        private static bool IsValidQuality(string value)
        {
            return Array.IndexOf(QualityKeys, value) >= 0;
        }

        private static string QualityLabel(string key)
        {
            int index = Array.IndexOf(QualityKeys, key);
            return index >= 0 ? QualityNames[index] : QualityNames[0];
        }

        private static readonly string[] ThemeKeys = { "light", "dark", "system" };
        private static readonly string[] ThemeNames = { "浅色", "深色", "跟随系统" };
        private static readonly string[] KeymapKeys = { "smart", "strict", "swap" };
        private static readonly string[] KeymapNames = { "智能混合", "严格直通", "全互换" };

        private static bool IsValidTheme(string value) { return Array.IndexOf(ThemeKeys, value) >= 0; }

        private static string HashPin(string pin)
        {
            using (var sha = SHA256.Create())
            {
                byte[] digest = sha.ComputeHash(Encoding.UTF8.GetBytes("NMDesktop-app-lock-v1:" + pin));
                var hex = new StringBuilder(digest.Length * 2);
                foreach (byte item in digest) hex.Append(item.ToString("x2"));
                return hex.ToString();
            }
        }

        private void VerifyAppLock()
        {
            if (String.IsNullOrEmpty(appPin)) return;
            StackPanel body;
            var modal = CreateGlassModal("应用锁验证", 400, 232, out body);
            body.Children.Add(MakeText("本机已启用应用锁，请输入 4–12 位数字 PIN 继续使用。", 12.5, false, GlassTheme.Muted));
            var pinBox = new System.Windows.Controls.PasswordBox
            {
                MaxLength = 12, Margin = new Thickness(0, 10, 0, 0),
                Foreground = GlassTheme.Ink, Background = GlassTheme.GlassElevatedFill,
                BorderBrush = GlassTheme.WellBorder, VerticalContentAlignment = VerticalAlignment.Center
            };
            body.Children.Add(WrapModalInput(pinBox));
            var unlock = new GlassButton("解锁", true, 18, 13.5) { Height = 36, Margin = new Thickness(0, 12, 0, 0) };
            unlock.Click += delegate
            {
                if (HashPin(pinBox.Password.Trim()) == appPin) modal.Close();
                else SetClient("PIN 不正确，请重试。", true);
            };
            body.Children.Add(unlock);
            pinBox.Focus();
            modal.ShowDialog();
        }

        private static string ThemeLabel(string key)
        {
            int index = Array.IndexOf(ThemeKeys, key);
            return index >= 0 ? ThemeNames[index] : ThemeNames[0];
        }

        private static bool ResolveDarkTheme(string key)
        {
            if (key == "dark") return true;
            if (key == "system")
            {
                try
                {
                    using (var reg = Microsoft.Win32.Registry.CurrentUser.OpenSubKey(
                        @"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"))
                    {
                        object value = reg == null ? null : reg.GetValue("AppsUseLightTheme");
                        if (value is int) return (int)value == 0;
                    }
                }
                catch { }
            }
            return false;
        }

        private void ApplySelectedTheme()
        {
            bool dark = ResolveDarkTheme(theme);
            GlassTheme.ApplyTheme(dark);
            if (Content != null) Content = BuildRootShell();
        }

        private static string FormatDeviceId(string raw)
        {
            if (string.IsNullOrEmpty(raw)) return "";
            if (raw.Length == 10) return raw.Substring(0, 3) + " " + raw.Substring(3, 3) + " " + raw.Substring(6);
            return raw;
        }

        private void ToggleCodeReveal()
        {
            codeRevealed = !codeRevealed;
            revealButton.Text = codeRevealed ? "隐藏" : "显示";
            localCodeField.Visibility = codeRevealed ? Visibility.Visible : Visibility.Collapsed;
            localCodeMask.Visibility = codeRevealed ? Visibility.Collapsed : Visibility.Visible;
            if (codeRevealed) localCodeField.Focus();
        }

        private void SyncCodeMask()
        {
            int len = string.IsNullOrEmpty(localCodeField.Text) ? 8 : Math.Max(6, localCodeField.Text.Length);
            localCodeMask.Text = new string('•', len);
        }

        private UIElement BuildRootShell()
        {
            var outerFrame = new Border
            {
                CornerRadius = new CornerRadius(24),
                Background = GlassTheme.WindowCanvas,
                BorderBrush = GlassTheme.SpecularBorder,
                BorderThickness = new Thickness(1),
                ClipToBounds = true
            };

            var rootLayer = new Grid();

            // iOS 27 Ambient Liquid Light Refraction Field
            var ambientCanvas = new Canvas { IsHitTestVisible = false };
            var orbIce = new Ellipse
            {
                Width = 440,
                Height = 440,
                Fill = new RadialGradientBrush(Color.FromArgb(145, 178, 218, 255), Color.FromArgb(0, 255, 255, 255)),
                Effect = new BlurEffect { Radius = 68 }
            };
            Canvas.SetLeft(orbIce, -90);
            Canvas.SetTop(orbIce, -110);
            ambientCanvas.Children.Add(orbIce);

            var orbMint = new Ellipse
            {
                Width = 420,
                Height = 420,
                Fill = new RadialGradientBrush(Color.FromArgb(135, 186, 244, 226), Color.FromArgb(0, 255, 255, 255)),
                Effect = new BlurEffect { Radius = 72 }
            };
            Canvas.SetRight(orbMint, -100);
            Canvas.SetTop(orbMint, 90);
            ambientCanvas.Children.Add(orbMint);

            var orbPearl = new Ellipse
            {
                Width = 500,
                Height = 360,
                Fill = new RadialGradientBrush(Color.FromArgb(120, 214, 222, 255), Color.FromArgb(0, 255, 255, 255)),
                Effect = new BlurEffect { Radius = 76 }
            };
            Canvas.SetLeft(orbPearl, 280);
            Canvas.SetBottom(orbPearl, -120);
            ambientCanvas.Children.Add(orbPearl);

            rootLayer.Children.Add(ambientCanvas);

            var mainGrid = new Grid();
            mainGrid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(62) });
            mainGrid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
            mainGrid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(34) });

            var header = BuildTopHeader();
            Grid.SetRow(header, 0);
            mainGrid.Children.Add(header);

            var bodyGrid = new Grid { Margin = new Thickness(16, 4, 16, 10) };
            bodyGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(236) });
            bodyGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(14) });
            bodyGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

            var rail = BuildSidebarRail();
            Grid.SetColumn(rail, 0);
            bodyGrid.Children.Add(rail);

            var workspace = BuildWorkspaceGrid();
            Grid.SetColumn(workspace, 2);
            bodyGrid.Children.Add(workspace);

            Grid.SetRow(bodyGrid, 1);
            mainGrid.Children.Add(bodyGrid);

            var footer = BuildFooterBar();
            Grid.SetRow(footer, 2);
            mainGrid.Children.Add(footer);

            rootLayer.Children.Add(mainGrid);
            outerFrame.Child = rootLayer;
            return outerFrame;
        }

        private UIElement BuildTopHeader()
        {
            var bar = new Border
            {
                Background = GlassTheme.DarkMode ? GlassTheme.GlassWellFill : new SolidColorBrush(Color.FromArgb(148, 255, 255, 255)),
                BorderBrush = GlassTheme.HairlineDivider,
                BorderThickness = new Thickness(0, 0, 0, 1),
                Padding = new Thickness(18, 0, 16, 0)
            };
            bar.MouseLeftButtonDown += delegate(object s, MouseButtonEventArgs e)
            {
                if (e.ClickCount == 2)
                {
                    WindowState = WindowState == WindowState.Maximized ? WindowState.Normal : WindowState.Maximized;
                }
                else if (e.ButtonState == MouseButtonState.Pressed)
                {
                    try { DragMove(); } catch { }
                }
            };

            var grid = new Grid();
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

            var left = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
            UIElement emblemContent;
            if (Icon != null)
            {
                emblemContent = new Image
                {
                    Source = Icon,
                    Width = 36,
                    Height = 36,
                    Stretch = Stretch.UniformToFill
                };
            }
            else
            {
                emblemContent = new TextBlock
                {
                    Text = "N",
                    FontSize = 18,
                    FontWeight = FontWeights.Bold,
                    Foreground = GlassTheme.Accent,
                    HorizontalAlignment = HorizontalAlignment.Center,
                    VerticalAlignment = VerticalAlignment.Center
                };
            }
            var emblem = new Border
            {
                Width = 36,
                Height = 36,
                CornerRadius = new CornerRadius(11),
                Background = GlassTheme.GlassElevatedFill,
                BorderBrush = GlassTheme.PureWhite,
                BorderThickness = new Thickness(1),
                ClipToBounds = true,
                Effect = GlassTheme.PillShadow(GlassTheme.AccentColor, 0.18),
                Margin = new Thickness(0, 0, 11, 0),
                Child = emblemContent
            };
            left.Children.Add(emblem);
            left.Children.Add(new TextBlock
            {
                Text = "NMdesk",
                FontSize = 21,
                FontWeight = FontWeights.Bold,
                Foreground = GlassTheme.Ink,
                VerticalAlignment = VerticalAlignment.Center,
                Margin = new Thickness(0, 0, 12, 0)
            });
            left.Children.Add(new TextBlock
            {
                Text = Environment.MachineName,
                FontSize = 13,
                Foreground = GlassTheme.Muted,
                VerticalAlignment = VerticalAlignment.Center
            });
            Grid.SetColumn(left, 0);
            grid.Children.Add(left);

            var right = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
            var statusPill = new Border
            {
                CornerRadius = new CornerRadius(16),
                Background = GlassTheme.GlassWellFill,
                BorderBrush = GlassTheme.SpecularBorder,
                BorderThickness = new Thickness(1),
                Padding = new Thickness(13, 6, 13, 6),
                Margin = new Thickness(0, 0, 10, 0),
                VerticalAlignment = VerticalAlignment.Center,
                Child = onlineSummary
            };
            right.Children.Add(statusPill);

            copyHeaderButton.Margin = new Thickness(0, 0, 8, 0);
            right.Children.Add(copyHeaderButton);

            var shotBtn = new GlassButton("截屏", false, 16, 13) { Height = 34, Margin = new Thickness(0, 0, 6, 0) };
            shotBtn.Click += delegate { CaptureScreenshot(); };
            right.Children.Add(shotBtn);

            var recBtn = new GlassButton("录屏", false, 16, 13) { Height = 34, Margin = new Thickness(0, 0, 6, 0) };
            recBtn.Click += delegate { ToggleRecording(); };
            right.Children.Add(recBtn);

            var curtainBtn = new GlassButton("防窥", false, 16, 13) { Height = 34, Margin = new Thickness(0, 0, 8, 0) };
            curtainBtn.Click += delegate { TogglePrivacyCurtain(); };
            right.Children.Add(curtainBtn);

            var termBtn = new GlassButton("终端", false, 16, 13) { Height = 34, Margin = new Thickness(0, 0, 6, 0) };
            termBtn.Click += delegate { ShowRemoteTerminal(); };
            right.Children.Add(termBtn);

            var toolboxBtn = new GlassButton("工具箱", false, 16, 13) { Height = 34, Margin = new Thickness(0, 0, 8, 0) };
            toolboxBtn.Click += delegate { ShowToolbox(); };
            right.Children.Add(toolboxBtn);

            var wallBtn = new GlassButton("屏幕墙", false, 16, 13) { Height = 34, Margin = new Thickness(0, 0, 6, 0) };
            wallBtn.Click += delegate { ShowWorkbench(true); };
            right.Children.Add(wallBtn);

            var dashBtn = new GlassButton("工作台", false, 16, 13) { Height = 34, Margin = new Thickness(0, 0, 8, 0) };
            dashBtn.Click += delegate { ShowWorkbench(false); };
            right.Children.Add(dashBtn);

            var topSettings = new GlassButton("设置", false, 16, 13) { Height = 34, Margin = new Thickness(0, 0, 8, 0) };
            topSettings.Click += delegate { ShowSettingsDialog(); };
            right.Children.Add(topSettings);

            var trayBtn = new GlassButton("托盘", false, 16, 13) { Height = 34, Margin = new Thickness(0, 0, 12, 0) };
            trayBtn.Click += delegate { HideToTray(); };
            right.Children.Add(trayBtn);

            var minBtn = new GlassButton("—", false, 15, 13) { Width = 32, Height = 30, Padding = new Thickness(0), Margin = new Thickness(0, 0, 6, 0) };
            minBtn.Click += delegate { WindowState = WindowState.Minimized; };
            var maxBtn = new GlassButton("□", false, 15, 12) { Width = 32, Height = 30, Padding = new Thickness(0), Margin = new Thickness(0, 0, 6, 0) };
            maxBtn.Click += delegate { WindowState = WindowState == WindowState.Maximized ? WindowState.Normal : WindowState.Maximized; };
            var closeBtn = new GlassButton("×", false, 15, 15) { Width = 32, Height = 30, Padding = new Thickness(0) };
            closeBtn.Click += delegate { HideToTray(); };

            right.Children.Add(minBtn);
            right.Children.Add(maxBtn);
            right.Children.Add(closeBtn);

            Grid.SetColumn(right, 2);
            grid.Children.Add(right);

            bar.Child = grid;
            return bar;
        }

        private UIElement BuildSidebarRail()
        {
            var card = CreateGlassSurface(new Thickness(16));
            var grid = new Grid();
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(18) });
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(18) });
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

            var localHeader = MakeText("本机工作站", 13, true, GlassTheme.Muted);
            localHeader.Margin = new Thickness(2, 0, 0, 8);
            Grid.SetRow(localHeader, 0);
            grid.Children.Add(localHeader);

            var localWell = new Border
            {
                CornerRadius = new CornerRadius(18),
                Background = GlassTheme.GlassElevatedFill,
                BorderBrush = GlassTheme.SpecularBorder,
                BorderThickness = new Thickness(1),
                Padding = new Thickness(12, 11, 12, 11)
            };
            var localRow = new Grid();
            localRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(36) });
            localRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(10) });
            localRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            localRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

            var iconBox = new Border
            {
                Width = 36,
                Height = 36,
                CornerRadius = new CornerRadius(12),
                Background = GlassTheme.GlassTintedFill,
                BorderBrush = GlassTheme.PureWhite,
                BorderThickness = new Thickness(1),
                Child = BuildMonitorGlyph(18, GlassTheme.Accent)
            };
            Grid.SetColumn(iconBox, 0);
            localRow.Children.Add(iconBox);

            var idStack = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
            var machineText = MakeText(Environment.MachineName, 14, true, GlassTheme.Ink);
            machineText.TextTrimming = TextTrimming.CharacterEllipsis;
            idStack.Children.Add(machineText);
            idStack.Children.Add(sidebarIdLabel);
            Grid.SetColumn(idStack, 2);
            localRow.Children.Add(idStack);

            Grid.SetColumn(railDot, 3);
            localRow.Children.Add(railDot);
            localWell.Child = localRow;
            Grid.SetRow(localWell, 1);
            grid.Children.Add(localWell);

            var historyHeader = MakeText("伙伴设备概览", 13, true, GlassTheme.Muted);
            historyHeader.Margin = new Thickness(2, 0, 0, 8);
            Grid.SetRow(historyHeader, 3);
            grid.Children.Add(historyHeader);

            var historyWell = new Border
            {
                CornerRadius = new CornerRadius(18),
                Background = GlassTheme.GlassWellFill,
                BorderBrush = GlassTheme.WellBorder,
                BorderThickness = new Thickness(1),
                Padding = new Thickness(14, 12, 14, 12)
            };
            var historyStack = new StackPanel();
            historyStack.Children.Add(knownDeviceLabel);
            var interopHint = MakeText("支持 Windows 与 arm64 Android 双向远控及文件传输", 12, false, GlassTheme.Muted);
            interopHint.TextWrapping = TextWrapping.Wrap;
            interopHint.Margin = new Thickness(0, 5, 0, 0);
            historyStack.Children.Add(interopHint);
            historyWell.Child = historyStack;
            Grid.SetRow(historyWell, 4);
            grid.Children.Add(historyWell);

            var guideWell = new Border
            {
                CornerRadius = new CornerRadius(18),
                Background = GlassTheme.GlassWellFill,
                BorderBrush = GlassTheme.WellBorder,
                BorderThickness = new Thickness(1),
                Padding = new Thickness(14, 12, 14, 12)
            };
            var guideStack = new StackPanel();
            guideStack.Children.Add(MakeText("快速互联提示", 13, true, GlassTheme.Ink));
            var tipText = MakeText("首次连接粘贴对方连接凭据，成功后输入十位设备 ID 或双击历史记录即可直连。", 12, false, GlassTheme.Muted);
            tipText.TextWrapping = TextWrapping.Wrap;
            tipText.Margin = new Thickness(0, 5, 0, 0);
            guideStack.Children.Add(tipText);
            guideWell.Child = guideStack;
            Grid.SetRow(guideWell, 6);
            grid.Children.Add(guideWell);

            var bottomButtons = new Grid();
            bottomButtons.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            bottomButtons.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(8) });
            bottomButtons.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

            var hideBtn = new GlassButton("隐藏至托盘", false, 16, 12.5) { Height = 34 };
            hideBtn.Click += delegate { HideToTray(); };
            Grid.SetColumn(hideBtn, 0);
            bottomButtons.Children.Add(hideBtn);

            var quitBtn = new GlassButton("退出", false, 16, 12.5) { Height = 34 };
            quitBtn.Click += delegate { exiting = true; Close(); };
            Grid.SetColumn(quitBtn, 2);
            bottomButtons.Children.Add(quitBtn);

            Grid.SetRow(bottomButtons, 8);
            grid.Children.Add(bottomButtons);

            card.Child = grid;
            return card;
        }

        private UIElement BuildWorkspaceGrid()
        {
            var grid = new Grid();
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(290) });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(14) });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });

            var topRow = new Grid();
            topRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(56, GridUnitType.Star) });
            topRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(14) });
            topRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(44, GridUnitType.Star) });
            var localCard = BuildLocalHostCard();
            var partnerCard = BuildPartnerControlCard();
            Grid.SetColumn(localCard, 0);
            Grid.SetColumn(partnerCard, 2);
            topRow.Children.Add(localCard);
            topRow.Children.Add(partnerCard);
            Grid.SetRow(topRow, 0);
            grid.Children.Add(topRow);

            var bottomRow = new Grid();
            bottomRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(58, GridUnitType.Star) });
            bottomRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(14) });
            bottomRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(42, GridUnitType.Star) });
            var recentCard = BuildRecentConnectionsCard();
            var statusCard = BuildSecurityStatusCard();
            Grid.SetColumn(recentCard, 0);
            Grid.SetColumn(statusCard, 2);
            bottomRow.Children.Add(recentCard);
            bottomRow.Children.Add(statusCard);
            Grid.SetRow(bottomRow, 2);
            grid.Children.Add(bottomRow);

            return grid;
        }

        private UIElement BuildLocalHostCard()
        {
            var card = CreateGlassSurface(new Thickness(20, 16, 20, 16));
            var grid = new Grid();
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(12) });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(92) });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(10) });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(46) });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

            var head = new Grid();
            head.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            head.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            var title = MakeText("本机连接授权", 18, true, GlassTheme.Ink);
            Grid.SetColumn(title, 0);
            Grid.SetColumn(allowControlSwitch, 1);
            head.Children.Add(title);
            head.Children.Add(allowControlSwitch);
            Grid.SetRow(head, 0);
            grid.Children.Add(head);

            var sub = MakeText("通过连接凭据与验证码开放远程访问，支持 Windows 与 Android 端接入。", 12.5, false, GlassTheme.Muted);
            sub.Margin = new Thickness(0, 3, 0, 0);
            Grid.SetRow(sub, 1);
            grid.Children.Add(sub);

            var credGrid = new Grid();
            credGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(42, GridUnitType.Star) });
            credGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(10) });
            credGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(58, GridUnitType.Star) });

            var idWell = BuildCredentialWell("本机设备 ID", deviceIdLabel, copyDeviceIdButton);
            Grid.SetColumn(idWell, 0);
            credGrid.Children.Add(idWell);

            var codeHost = new Grid();
            codeHost.Children.Add(localCodeField);
            codeHost.Children.Add(localCodeMask);
            var codeWell = BuildCredentialWell("临时验证码", codeHost, revealButton, regenerateButton, copyCodeButton);
            Grid.SetColumn(codeWell, 2);
            credGrid.Children.Add(codeWell);

            Grid.SetRow(credGrid, 3);
            grid.Children.Add(credGrid);

            var longStrip = new Border
            {
                CornerRadius = new CornerRadius(16),
                Background = GlassTheme.GlassTintedFill,
                BorderBrush = GlassTheme.SpecularBorder,
                BorderThickness = new Thickness(1),
                Padding = new Thickness(14, 0, 12, 0)
            };
            var longRow = new Grid();
            longRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            longRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(10) });
            longRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            longRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(12) });
            longRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            longRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(6) });
            longRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            longRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            longRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

            var longTitle = MakeText("长期验证码", 13, true, GlassTheme.Ink);
            longTitle.VerticalAlignment = VerticalAlignment.Center;
            longStatusLabel.VerticalAlignment = VerticalAlignment.Center;
            changeLongButton.VerticalAlignment = VerticalAlignment.Center;
            clearLongButton.VerticalAlignment = VerticalAlignment.Center;
            viewTicketButton.VerticalAlignment = VerticalAlignment.Center;

            Grid.SetColumn(longTitle, 0);
            Grid.SetColumn(longStatusLabel, 2);
            Grid.SetColumn(changeLongButton, 4);
            Grid.SetColumn(clearLongButton, 6);
            Grid.SetColumn(viewTicketButton, 8);
            longRow.Children.Add(longTitle);
            longRow.Children.Add(longStatusLabel);
            longRow.Children.Add(changeLongButton);
            longRow.Children.Add(clearLongButton);
            longRow.Children.Add(viewTicketButton);
            longStrip.Child = longRow;

            Grid.SetRow(longStrip, 5);
            grid.Children.Add(longStrip);

            var bottomRow = new Grid();
            bottomRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            bottomRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(14) });
            bottomRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            Grid.SetColumn(shareButton, 0);
            hostStatusLabel.VerticalAlignment = VerticalAlignment.Center;
            hostStatusLabel.TextTrimming = TextTrimming.CharacterEllipsis;
            Grid.SetColumn(hostStatusLabel, 2);
            bottomRow.Children.Add(shareButton);
            bottomRow.Children.Add(hostStatusLabel);
            Grid.SetRow(bottomRow, 7);
            grid.Children.Add(bottomRow);

            card.Child = grid;
            return card;
        }

        private static UIElement BuildCredentialWell(string title, UIElement valueControl, params GlassButton[] buttons)
        {
            var well = new Border
            {
                CornerRadius = new CornerRadius(17),
                Background = GlassTheme.GlassWellFill,
                BorderBrush = GlassTheme.WellBorder,
                BorderThickness = new Thickness(1),
                Padding = new Thickness(13, 10, 11, 10)
            };
            var grid = new Grid();
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(28) });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });

            var header = new Grid();
            header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

            var lbl = MakeText(title, 12.5, true, GlassTheme.Muted);
            lbl.VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(lbl, 0);
            header.Children.Add(lbl);

            var actionRow = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
            for (int i = 0; i < buttons.Length; i++)
            {
                if (i > 0) buttons[i].Margin = new Thickness(4, 0, 0, 0);
                actionRow.Children.Add(buttons[i]);
            }
            Grid.SetColumn(actionRow, 1);
            header.Children.Add(actionRow);

            Grid.SetRow(header, 0);
            grid.Children.Add(header);

            var valueHolder = new Border { Padding = new Thickness(0, 4, 0, 0), Child = valueControl };
            Grid.SetRow(valueHolder, 1);
            grid.Children.Add(valueHolder);

            well.Child = grid;
            return well;
        }

        private UIElement BuildPartnerControlCard()
        {
            var card = CreateGlassSurface(new Thickness(20, 16, 20, 16));
            var grid = new Grid();
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(12) });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(46) });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(12) });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(8) });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });

            grid.Children.Add(MakeText("远控伙伴设备", 18, true, GlassTheme.Ink));
            var sub = MakeText("支持输入已保存的十位设备 ID，或直接粘贴连接凭据。", 12.5, false, GlassTheme.Muted);
            sub.Margin = new Thickness(0, 3, 0, 0);
            Grid.SetRow(sub, 1);
            grid.Children.Add(sub);

            var inputBar = new Grid();
            inputBar.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            inputBar.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(8) });
            inputBar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

            var inputFrame = new Border
            {
                CornerRadius = new CornerRadius(18),
                Background = GlassTheme.GlassWellFill,
                BorderBrush = GlassTheme.WellBorder,
                BorderThickness = new Thickness(1),
                Padding = new Thickness(14, 0, 12, 0)
            };
            var inputOverlay = new Grid();
            inputOverlay.Children.Add(partnerCue);
            inputOverlay.Children.Add(partnerTicketField);
            inputFrame.Child = inputOverlay;
            partnerTicketField.GotFocus += delegate { inputFrame.BorderBrush = GlassTheme.Accent; inputFrame.Background = GlassTheme.GlassElevatedFill; };
            partnerTicketField.LostFocus += delegate { inputFrame.BorderBrush = GlassTheme.WellBorder; inputFrame.Background = GlassTheme.GlassWellFill; };

            Grid.SetColumn(inputFrame, 0);
            connectButton.Height = 44;
            Grid.SetColumn(connectButton, 2);
            inputBar.Children.Add(inputFrame);
            inputBar.Children.Add(connectButton);
            Grid.SetRow(inputBar, 3);
            grid.Children.Add(inputBar);

            var actionsTop = new Grid();
            actionsTop.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            actionsTop.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(10) });
            actionsTop.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            Grid.SetColumn(sendFileButton, 0);
            Grid.SetColumn(watchButton, 2);
            actionsTop.Children.Add(sendFileButton);
            actionsTop.Children.Add(watchButton);
            Grid.SetRow(actionsTop, 5);
            grid.Children.Add(actionsTop);

            var actionsBottom = new Grid();
            actionsBottom.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            actionsBottom.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(10) });
            actionsBottom.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            Grid.SetColumn(settingsButton, 0);
            Grid.SetColumn(latencyButton, 2);
            actionsBottom.Children.Add(settingsButton);
            actionsBottom.Children.Add(latencyButton);
            Grid.SetRow(actionsBottom, 7);
            grid.Children.Add(actionsBottom);

            card.Child = grid;
            return card;
        }

        private UIElement BuildRecentConnectionsCard()
        {
            var card = CreateGlassSurface(new Thickness(20, 16, 20, 16));
            var grid = new Grid();
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(10) });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });

            grid.Children.Add(MakeText("最近连接", 18, true, GlassTheme.Ink));
            var sub = MakeText("双击记录即可立即重连，右键可发送文件或清除已保存的长期验证码。", 12.5, false, GlassTheme.Muted);
            sub.Margin = new Thickness(0, 3, 0, 0);
            Grid.SetRow(sub, 1);
            grid.Children.Add(sub);

            var well = new Border
            {
                CornerRadius = new CornerRadius(18),
                Background = GlassTheme.GlassWellFill,
                BorderBrush = GlassTheme.WellBorder,
                BorderThickness = new Thickness(1),
                Padding = new Thickness(10)
            };
            var container = new Grid();
            container.Children.Add(recentList);
            container.Children.Add(recentEmptyState);
            well.Child = container;

            Grid.SetRow(well, 3);
            grid.Children.Add(well);

            card.Child = grid;
            return card;
        }

        private FrameworkElement BuildEmptyHistory()
        {
            var stack = new StackPanel
            {
                VerticalAlignment = VerticalAlignment.Center,
                HorizontalAlignment = HorizontalAlignment.Center
            };
            var iconTile = new Border
            {
                Width = 54,
                Height = 54,
                CornerRadius = new CornerRadius(18),
                Background = GlassTheme.GlassElevatedFill,
                BorderBrush = GlassTheme.PureWhite,
                BorderThickness = new Thickness(1),
                HorizontalAlignment = HorizontalAlignment.Center,
                Margin = new Thickness(0, 0, 0, 10),
                Child = BuildMonitorGlyph(24, GlassTheme.Accent)
            };
            stack.Children.Add(iconTile);
            var emptyTitle = MakeText("暂无最近连接设备", 14.5, true, GlassTheme.Ink);
            emptyTitle.HorizontalAlignment = HorizontalAlignment.Center;
            stack.Children.Add(emptyTitle);
            var emptySub = MakeText("成功连接 Windows 或 Android 伙伴后，设备编号与名称会自动记录于此。", 12.5, false, GlassTheme.Muted);
            emptySub.HorizontalAlignment = HorizontalAlignment.Center;
            emptySub.Margin = new Thickness(0, 4, 0, 0);
            stack.Children.Add(emptySub);
            return stack;
        }

        private UIElement BuildSecurityStatusCard()
        {
            var card = CreateGlassSurface(new Thickness(20, 16, 20, 16));
            var grid = new Grid();
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(10) });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(64) });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(8) });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(64) });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(10) });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(10) });
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(36) });

            grid.Children.Add(MakeText("连接与安全状态", 18, true, GlassTheme.Ink));
            var sub = MakeText("端到端 QUIC 传输与 SPAKE2 双向验证。", 12.5, false, GlassTheme.Muted);
            sub.Margin = new Thickness(0, 3, 0, 0);
            Grid.SetRow(sub, 1);
            grid.Children.Add(sub);

            var row1 = new Grid();
            row1.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            row1.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(8) });
            row1.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            var cellProtect = BuildStatusMiniCell("会话保护", MakeText("全程端到端加密", 13, true, GlassTheme.Emerald));
            var cellFile = BuildStatusMiniCell("文件传输", receiveStatusLabel);
            Grid.SetColumn(cellProtect, 0);
            Grid.SetColumn(cellFile, 2);
            row1.Children.Add(cellProtect);
            row1.Children.Add(cellFile);
            Grid.SetRow(row1, 3);
            grid.Children.Add(row1);

            var row2 = new Grid();
            row2.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            row2.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(8) });
            row2.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            var cellAuth = BuildStatusMiniCell("认证方式", authMethodsLabel);
            var cellInterop = BuildStatusMiniCell("跨端架构", MakeText("Windows · Android", 13, true, GlassTheme.Accent));
            Grid.SetColumn(cellAuth, 0);
            Grid.SetColumn(cellInterop, 2);
            row2.Children.Add(cellAuth);
            row2.Children.Add(cellInterop);
            Grid.SetRow(row2, 5);
            grid.Children.Add(row2);

            var statusBanner = new Border
            {
                CornerRadius = new CornerRadius(15),
                Background = GlassTheme.GlassWellFill,
                BorderBrush = GlassTheme.WellBorder,
                BorderThickness = new Thickness(1),
                MinHeight = 42,
                Padding = new Thickness(13, 6, 13, 6),
                Child = clientStatusLabel
            };
            clientStatusLabel.VerticalAlignment = VerticalAlignment.Center;
            clientStatusLabel.TextTrimming = TextTrimming.CharacterEllipsis;
            Grid.SetRow(statusBanner, 7);
            grid.Children.Add(statusBanner);

            var bottomActions = new Grid();
            bottomActions.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            bottomActions.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(8) });
            bottomActions.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            var copyTicketBtn = new GlassButton("复制连接凭据", false, 16, 13);
            copyTicketBtn.Click += delegate { CopyTicket(); };
            var openSettingsBtn = new GlassButton("连接设置", false, 16, 13);
            openSettingsBtn.Click += delegate { ShowSettingsDialog(); };
            Grid.SetColumn(copyTicketBtn, 0);
            Grid.SetColumn(openSettingsBtn, 2);
            bottomActions.Children.Add(copyTicketBtn);
            bottomActions.Children.Add(openSettingsBtn);
            Grid.SetRow(bottomActions, 9);
            grid.Children.Add(bottomActions);

            card.Child = grid;
            return card;
        }

        private static UIElement BuildStatusMiniCell(string label, UIElement content)
        {
            var border = new Border
            {
                CornerRadius = new CornerRadius(15),
                Background = GlassTheme.GlassWellFill,
                BorderBrush = GlassTheme.WellBorder,
                BorderThickness = new Thickness(1),
                Padding = new Thickness(12, 8, 12, 8)
            };
            var stack = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
            stack.Children.Add(MakeText(label, 12, false, GlassTheme.Muted));
            var holder = new Border { Margin = new Thickness(0, 3, 0, 0), Child = content };
            stack.Children.Add(holder);
            border.Child = stack;
            return border;
        }

        private UIElement BuildFooterBar()
        {
            var bar = new Border
            {
                Background = new SolidColorBrush(Color.FromArgb(135, 255, 255, 255)),
                BorderBrush = GlassTheme.HairlineDivider,
                BorderThickness = new Thickness(0, 1, 0, 0),
                Padding = new Thickness(20, 0, 20, 0)
            };
            var grid = new Grid();
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            footerLabel.VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(footerLabel, 0);
            grid.Children.Add(footerLabel);

            emergencyBtn = new GlassButton("紧急断开本机连接", false, 14, 12) { Height = 26, Margin = new Thickness(0, 0, 12, 0), Visibility = Visibility.Collapsed };
            emergencyBtn.Click += delegate
            {
                StopListener();
                SetHost("已通过紧急断开终止本机连接。", true);
            };
            Grid.SetColumn(emergencyBtn, 1);
            grid.Children.Add(emergencyBtn);

            var versionText = MakeText("NM Desktop · iOS Glass 统一跨端版", 12, false, GlassTheme.Subtle);
            versionText.VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(versionText, 2);
            grid.Children.Add(versionText);

            bar.Child = grid;
            return bar;
        }

        private static Border CreateGlassSurface(Thickness padding)
        {
            return new Border
            {
                CornerRadius = new CornerRadius(24),
                Background = GlassTheme.GlassSurfaceFill,
                BorderBrush = GlassTheme.SpecularBorder,
                BorderThickness = new Thickness(1),
                Padding = padding,
                Effect = GlassTheme.CardShadow()
            };
        }

        private static UIElement BuildMonitorGlyph(double size, Brush stroke)
        {
            var canvas = new Grid { Width = size, Height = size, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
            var screen = new Rectangle
            {
                Width = size,
                Height = Math.Round(size * 0.68),
                RadiusX = 3.5,
                RadiusY = 3.5,
                Stroke = stroke,
                StrokeThickness = 1.8,
                VerticalAlignment = VerticalAlignment.Top
            };
            var stand = new Rectangle
            {
                Width = Math.Round(size * 0.5),
                Height = 1.8,
                Fill = stroke,
                VerticalAlignment = VerticalAlignment.Bottom,
                HorizontalAlignment = HorizontalAlignment.Center
            };
            canvas.Children.Add(screen);
            canvas.Children.Add(stand);
            return canvas;
        }

        private static TextBlock MakeText(string text, double size, bool bold, Brush color)
        {
            return new TextBlock
            {
                Text = text,
                FontSize = size,
                FontWeight = bold ? FontWeights.Bold : FontWeights.Normal,
                Foreground = color
            };
        }

        private static string NewCode()
        {
            const string alphabet = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
            byte[] random = new byte[8];
            using (var rng = RandomNumberGenerator.Create()) rng.GetBytes(random);
            char[] value = new char[random.Length];
            for (int i = 0; i < value.Length; i++) value[i] = alphabet[random[i] & 31];
            string code = new string(value);
            Array.Clear(random, 0, random.Length);
            Array.Clear(value, 0, value.Length);
            return code;
        }

        private static bool ValidCode(string code) { return code != null && Regex.IsMatch(code, @"\A[A-Za-z0-9]{6,32}\z"); }
        private static bool ValidLongCode(string code) { return code != null && Regex.IsMatch(code, @"\A[A-Za-z0-9]{8,32}\z"); }

        private static bool TryCopy(string value)
        {
            if (string.IsNullOrEmpty(value)) return false;
            try { WinForms.Clipboard.SetText(value); return true; }
            catch { return false; }
        }

        private void SetHost(string message, bool error = false)
        {
            hostStatusLabel.Text = message;
            hostStatusLabel.Foreground = error ? GlassTheme.Danger : (ticket != null ? GlassTheme.Emerald : GlassTheme.Muted);
        }

        private void SetClient(string message, bool error = false)
        {
            clientStatusLabel.Text = message;
            clientStatusLabel.Foreground = error ? GlassTheme.Danger : GlassTheme.Ink;
        }

        private void ExtractHelper()
        {
            if (File.Exists(helperPath)) return;
            Directory.CreateDirectory(helperDirectory);
            string partial = helperPath + ".tmp";
            using (Stream source = Assembly.GetExecutingAssembly().GetManifestResourceStream("Nm.Session"))
            {
                if (source == null) throw new InvalidOperationException("Embedded session binary missing.");
                using (var destination = new FileStream(partial, FileMode.Create, FileAccess.Write, FileShare.None))
                    source.CopyTo(destination);
            }
            if (File.Exists(helperPath)) File.Delete(partial);
            else File.Move(partial, helperPath);
        }

        private static string QuoteArgument(string value)
        {
            // Standard Windows command-line quoting: escape embedded quotes and
            // double trailing backslashes before the closing quote.
            var quoted = new StringBuilder("\"");
            int backslashes = 0;
            foreach (char c in value)
            {
                if (c == '\\') { backslashes++; continue; }
                if (c == '"')
                {
                    quoted.Append('\\', backslashes * 2 + 1);
                    quoted.Append('"');
                    backslashes = 0;
                    continue;
                }
                if (backslashes > 0) { quoted.Append('\\', backslashes); backslashes = 0; }
                quoted.Append(c);
            }
            quoted.Append('\\', backslashes * 2);
            quoted.Append('"');
            return quoted.ToString();
        }

        private void StartSession(string mode, string target, string code, bool hosting, string path = null,
            bool useLong = false, string expectedPeer = null, bool usedRememberedCode = false)
        {
            ExtractHelper();
            string arguments = mode + (useLong ? "-long" : "") + " " + QuoteArgument(identityPath);
            if (target != null) arguments += " " + QuoteArgument(target);
            if (path != null)
            {
                if (mode == "send-batch")
                {
                    foreach (string item in path.Split('\n')) arguments += " " + QuoteArgument(item);
                }
                else arguments += " " + QuoteArgument(path);
            }
            var info = new ProcessStartInfo(helperPath, arguments)
            {
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardInput = true,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
                StandardOutputEncoding = Encoding.UTF8,
                StandardErrorEncoding = Encoding.UTF8
            };
            if (hosting)
            {
                if (deviceNumber != null) info.EnvironmentVariables["NMDESK_DEVICE_ID"] = deviceNumber;
                info.EnvironmentVariables["NMDESK_DEVICE_NAME"] = Environment.MachineName;
            }
            info.EnvironmentVariables["NMDESK_CLIPBOARD"] = clipboardSyncSwitch.IsChecked ? "1" : "0";
            info.EnvironmentVariables["NMDESK_QUALITY"] = IsValidQuality(quality) ? quality : "auto";
            info.EnvironmentVariables["NMDESK_DISPLAY"] = display ?? "0:0";
            info.EnvironmentVariables["NMDESK_AUDIO"] = audioSwitch.IsChecked ? "1" : "0";
            info.EnvironmentVariables["NMDESK_MANUAL_CONFIRM"] = manualConfirmSwitch.IsChecked ? "1" : "0";
            info.EnvironmentVariables["NMDESK_TRUST_PAIRED"] = trustPairedSwitch.IsChecked ? "1" : "0";
            info.EnvironmentVariables["NMDESK_KEYMAP"] = Array.IndexOf(KeymapKeys, keymap) >= 0 ? keymap : "smart";
            info.EnvironmentVariables["NMDESK_DISCOVERY"] = "1";
            var process = new Process { StartInfo = info };
            string remoteNumber = null, remoteName = null;
            string newLongCode = useLong && !usedRememberedCode && (mode == "remote" || mode == "watch") ? code : null;
            bool rejected = false, ready = false;
            process.OutputDataReceived += delegate(object sender, DataReceivedEventArgs e)
            {
                if (e.Data == null) return;
                Ui(delegate
                {
                    if (hosting && listener == process && e.Data.StartsWith("Received file: ", StringComparison.Ordinal))
                    {
                        string detail = e.Data.Substring("Received file: ".Length);
                        SetHost("已收到文件并保存：" + detail);
                    }
                    if (hosting && listener == process && e.Data.StartsWith("Ticket: ", StringComparison.Ordinal))
                    {
                        ticket = e.Data.Substring(8);
                        UpdateHostControls();
                        SetHost(allowControlSwitch.IsChecked ? "等待连接 · 允许查看和操作" : "等待连接 · 仅允许查看");
                    }
                    if (!hosting && outgoing == process)
                    {
                        var match = Regex.Match(e.Data, @"application ping: (\d+(?:\.\d+)?) ms");
                        if (match.Success) SetClient("连接验证通过 · 往返延迟 " + match.Groups[1].Value + " ms");
                        if (e.Data.StartsWith("Sent file: ", StringComparison.Ordinal))
                            SetClient("文件传输完成，对方已完成哈希校验并保存。");
                        if (e.Data.StartsWith("Sent batch: ", StringComparison.Ordinal))
                            SetClient("批量文件传输完成，对方已逐项校验并保存。");
                        if (e.Data == "Remote authentication rejected.") rejected = true;
                        const string devicePrefix = "Remote device: ";
                        if (e.Data.StartsWith(devicePrefix, StringComparison.Ordinal))
                        {
                            var fields = e.Data.Substring(devicePrefix.Length).Split(new[] { '|' }, 2);
                            if (fields.Length == 2) { remoteNumber = fields[0]; remoteName = fields[1]; }
                        }
                        const string prefix = "Remote session ready: ";
                        if (!ready && e.Data.StartsWith(prefix, StringComparison.Ordinal))
                        {
                            ready = true;
                            string peer = e.Data.Substring(prefix.Length);
                            bool saved = peer == expectedPeer && history.Record(peer, target, remoteNumber, remoteName, mode == "watch", newLongCode);
                            newLongCode = null;
                            RefreshHistory();
                            SetClient(saved ? (mode == "watch" ? "正在观看远端画面" : "已建立远程控制会话") : "已连接，但最近记录保存失败。", !saved);
                        }
                    }
                });
            };
            process.ErrorDataReceived += delegate(object sender, DataReceivedEventArgs e)
            {
                if (!hosting || e.Data == null) return;
                Ui(delegate
                {
                    if (listener != process) return;
                    if (e.Data.StartsWith("Pending confirmation from ", StringComparison.Ordinal))
                    {
                        HandleConsentRequest(e.Data.Substring("Pending confirmation from ".Length).Trim());
                        return;
                    }
                    if (ticket == null) return;
                    if (e.Data == "Authenticated viewer connected.") SetHost("远端伙伴设备已接入");
                    else if (e.Data.StartsWith("Remote input unavailable:", StringComparison.Ordinal))
                        SetHost("当前安全桌面未接收远程键鼠输入。", true);
                    else if (e.Data == "Viewer disconnected." || e.Data.StartsWith("Viewer ended:", StringComparison.Ordinal))
                        SetHost(allowControlSwitch.IsChecked ? "等待连接 · 允许查看和操作" : "等待连接 · 仅允许查看");
                });
            };
            try
            {
                if (!process.Start()) throw new InvalidOperationException();
                if (hosting) listener = process; else outgoing = process;
                process.BeginOutputReadLine();
                process.BeginErrorReadLine();
                process.StandardInput.WriteLine(code);
                process.StandardInput.Close();
            }
            catch
            {
                if (hosting) listener = null; else outgoing = null;
                StopProcess(process, false);
                process.Dispose();
                throw;
            }
            Task.Run(delegate
            {
                int exitCode;
                try { process.WaitForExit(); exitCode = process.ExitCode; }
                catch (InvalidOperationException) { exitCode = 1; }
                Ui(delegate
                {
                    if (hosting && listener == process)
                    {
                        listener = null;
                        ticket = null;
                        UpdateHostControls();
                        SetHost("本机连接已结束，请检查网络和屏幕权限后重试。", exitCode != 0);
                    }
                    if (!hosting && outgoing == process)
                    {
                        outgoing = null;
                        UpdateClientControls();
                        newLongCode = null;
                        if (rejected && usedRememberedCode && !ready)
                        {
                            var entry = history.Find(expectedPeer);
                            if (entry != null) { history.ForgetCode(entry); RefreshHistory(); }
                            SetClient("对方未接受已记住的长期验证码，请重新输入。", true);
                            StartOutgoing(mode, target, expectedPeer, path, false);
                            return;
                        }
                        if (exitCode != 0)
                        {
                            SetClient(mode == "send" || mode == "send-batch"
                                ? (rejected ? "验证码未通过验证，文件未发送。" : "无法保存文件，请确认对方已开启接收目录。")
                                : rejected ? "验证码未通过验证，请核对后重试。" : "连接失败或已中断，请核对凭据、验证码及对方在线状态。", true);
                        }
                        else if (mode == "remote" || mode == "watch")
                        {
                            SetClient("远程会话已结束");
                        }
                    }
                });
                process.Dispose();
            });
        }

        private async void StartListener()
        {
            if (startingListener) return;
            if (!ValidCode(localCodeField.Text))
            {
                SetHost("验证码需为 6 至 32 位英文字母或数字。", true);
                return;
            }
            startingListener = true;
            try
            {
                if (deviceNumber == null) deviceNumber = await Task.Run(() => DeviceId.ForCurrentMachine());
                if (exiting) return;
                string activeReceiveDir = (receiveDirectory != null && Directory.Exists(receiveDirectory)) ? receiveDirectory : null;
                StartSession(allowControlSwitch.IsChecked ? "control" : "host", null, localCodeField.Text, true, activeReceiveDir);
                UpdateHostControls();
                SetHost("正在准备本机加密端点…");
            }
            catch
            {
                SetHost("无法开启本机连接，请重试。", true);
            }
            finally
            {
                startingListener = false;
            }
        }

        private void OpenRecent(string overrideMode = null)
        {
            var item = recentList.SelectedItem as ListBoxItem;
            var entry = item != null ? item.Tag as RecentConnection : null;
            if (entry == null || outgoing != null || connecting) return;
            if (entry.Ticket == null)
            {
                SetClient("此历史记录需要重新粘贴一次对方的连接凭据。", true);
                return;
            }
            partnerTicketField.Text = entry.Number != null ? FormatDeviceId(entry.Number) : entry.Ticket;
            Connect(overrideMode ?? (entry.Watch ? "watch" : "remote"), entry);
        }

        private string TicketPeer(string target)
        {
            using (var process = Process.Start(new ProcessStartInfo(helperPath, "ticket-peer " + QuoteArgument(target))
            {
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardInput = true,
                RedirectStandardOutput = true
            }))
            {
                if (process == null) return null;
                process.StandardInput.Close();
                if (!process.WaitForExit(4000))
                {
                    StopProcess(process, false);
                    return null;
                }
                var peer = process.StandardOutput.ReadToEnd().Trim();
                return process.ExitCode == 0 && RecentConnections.ValidPeer(peer) ? peer : null;
            }
        }

        private async void Connect(string mode, RecentConnection selection = null)
        {
            if (outgoing != null || connecting) return;
            string target = partnerTicketField.Text.Trim();
            string number = target.Replace(" ", "").Replace("-", "");
            if (selection == null && RecentConnections.ValidNumber(number))
            {
                foreach (var entry in history.Entries)
                {
                    if (entry.Number != number || entry.Ticket == null) continue;
                    if (selection != null)
                    {
                        SetClient("此设备 ID 对应多条记录，请从下方最近连接中选择。", true);
                        return;
                    }
                    selection = entry;
                }
                if (selection == null)
                {
                    SetClient("首次连接这台设备时，请先粘贴对方的连接凭据。", true);
                    return;
                }
            }
            if (selection != null) target = selection.Ticket;
            if (!RecentConnections.ValidTicket(target))
            {
                SetClient("请输入已保存的十位设备 ID，或粘贴完整的连接凭据。", true);
                partnerTicketField.Focus();
                return;
            }
            connecting = true;
            UpdateClientControls();
            try
            {
                ExtractHelper();
                string peer = await Task.Run(() => TicketPeer(target));
                if (exiting) return;
                if (peer == null || (selection != null && peer != selection.Peer))
                {
                    SetClient("连接凭据无法通过校验，请重新粘贴对方当前的连接凭据。", true);
                    return;
                }
                string path = null;
                if (mode == "send")
                {
                    using (var picker = new WinForms.OpenFileDialog { Title = "选择要发送到伙伴设备的文件（可多选，单个最大 1 GiB）", CheckFileExists = true, Multiselect = true })
                    {
                        if (picker.ShowDialog() != WinForms.DialogResult.OK) return;
                        if (picker.FileNames.Length > 1) mode = "send-batch";
                        path = string.Join("\n", picker.FileNames);
                    }
                }
                StartOutgoing(mode, target, peer, path, mode == "remote" || mode == "watch" || mode == "send" || mode == "ping");
            }
            catch
            {
                SetClient("无法发起连接，请重试。", true);
            }
            finally
            {
                connecting = false;
                if (!exiting) UpdateClientControls();
            }
        }

        private void StartOutgoing(string mode, string target, string peer, string path, bool allowRemembered)
        {
            string code = allowRemembered ? history.ReadCode(history.Find(peer)) : null;
            bool remembered = code != null;
            bool useLong = remembered;
            if (!remembered) code = AskPartnerCodeDialog(out useLong, mode == "remote" || mode == "watch");
            if (code == null) return;
            try
            {
                StartSession(mode, target, code, false, path, useLong, peer, remembered);
                UpdateClientControls();
                SetClient(mode == "ping" ? "正在测试端到端延迟…" : mode == "send" || mode == "send-batch" ? "正在加密传输文件并校验完整性…" : "正在连接远端伙伴设备…");
            }
            catch
            {
                SetClient("无法发起连接，请重试。", true);
            }
        }

        private Window CreateGlassModal(string title, double width, double height, out StackPanel body)
        {
            var modal = new Window
            {
                Title = title,
                Width = width,
                Height = height,
                Owner = this,
                WindowStartupLocation = WindowStartupLocation.CenterOwner,
                ResizeMode = ResizeMode.NoResize,
                ShowInTaskbar = false,
                FontFamily = artFont,
                FontSize = 14,
                Foreground = GlassTheme.Ink,
                Background = Brushes.Transparent
            };
            WindowChrome.SetWindowChrome(modal, new WindowChrome
            {
                CaptionHeight = 0,
                CornerRadius = new CornerRadius(24),
                GlassFrameThickness = new Thickness(-1),
                ResizeBorderThickness = new Thickness(0),
                UseAeroCaptionButtons = false
            });
            modal.SourceInitialized += delegate { DwmGlass.Apply(modal); };

            var frame = new Border
            {
                CornerRadius = new CornerRadius(24),
                Background = new LinearGradientBrush(Color.FromArgb(246, 255, 255, 255), Color.FromArgb(236, 241, 247, 255), new Point(0, 0), new Point(1, 1)),
                BorderBrush = GlassTheme.SpecularBorder,
                BorderThickness = new Thickness(1),
                Padding = new Thickness(24, 20, 24, 20)
            };

            var root = new Grid();
            root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });

            var header = new Grid { Margin = new Thickness(0, 0, 0, 12) };
            header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            header.MouseLeftButtonDown += delegate(object s, MouseButtonEventArgs e)
            {
                if (e.ButtonState == MouseButtonState.Pressed) { try { modal.DragMove(); } catch { } }
            };

            var heading = MakeText(title, 18.5, true, GlassTheme.Ink);
            heading.VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(heading, 0);
            header.Children.Add(heading);

            var closeBtn = new GlassButton("×", false, 15, 15) { Width = 30, Height = 30, Padding = new Thickness(0) };
            closeBtn.Click += delegate { modal.DialogResult = false; modal.Close(); };
            Grid.SetColumn(closeBtn, 1);
            header.Children.Add(closeBtn);

            Grid.SetRow(header, 0);
            root.Children.Add(header);

            body = new StackPanel();
            Grid.SetRow(body, 1);
            root.Children.Add(body);

            frame.Child = root;
            modal.Content = frame;
            modal.PreviewKeyDown += delegate(object s, KeyEventArgs e)
            {
                if (e.Key == Key.Escape)
                {
                    e.Handled = true;
                    modal.DialogResult = false;
                    modal.Close();
                }
            };
            return modal;
        }

        private Border WrapModalInput(UIElement input)
        {
            return new Border
            {
                CornerRadius = new CornerRadius(15),
                Background = GlassTheme.GlassElevatedFill,
                BorderBrush = GlassTheme.WellBorder,
                BorderThickness = new Thickness(1),
                Height = 42,
                Padding = new Thickness(12, 0, 12, 0),
                Child = input
            };
        }

        private void ShowDeviceMetadataDialog(RecentConnection entry)
        {
            if (entry == null) return;
            StackPanel body;
            var modal = CreateGlassModal("设备备注与分组", 440, 320, out body);
            var hint = MakeText("备注与分组仅保存在本机，用于标记常用设备（支持星标与自定义分组名）。", 12.5, false, GlassTheme.Muted);
            hint.TextWrapping = TextWrapping.Wrap;
            hint.Margin = new Thickness(0, 0, 0, 10);
            body.Children.Add(hint);

            body.Children.Add(MakeText("备注（最多 120 字节）", 12.5, true, GlassTheme.Muted));
            var noteBox = new TextBox
            {
                Text = entry.Note ?? "", MaxLength = 120, FontFamily = artFont, FontSize = 14,
                Foreground = GlassTheme.Ink, Background = Brushes.Transparent, BorderThickness = new Thickness(0),
                VerticalContentAlignment = VerticalAlignment.Center, Margin = new Thickness(0, 4, 0, 10)
            };
            body.Children.Add(WrapModalInput(noteBox));

            body.Children.Add(MakeText("分组（最多 60 字节）", 12.5, true, GlassTheme.Muted));
            var groupBox = new TextBox
            {
                Text = entry.Group ?? "", MaxLength = 60, FontFamily = artFont, FontSize = 14,
                Foreground = GlassTheme.Ink, Background = Brushes.Transparent, BorderThickness = new Thickness(0),
                VerticalContentAlignment = VerticalAlignment.Center, Margin = new Thickness(0, 4, 0, 0)
            };
            body.Children.Add(WrapModalInput(groupBox));

            var saveBtn = new GlassButton("保存设备信息", true, 18, 13.5) { Height = 36, Margin = new Thickness(0, 12, 0, 0) };
            saveBtn.Click += delegate
            {
                bool saved = history.SetMetadata(entry, noteBox.Text.Trim(), entry.Starred, groupBox.Text.Trim());
                RefreshHistory();
                SetClient(saved ? "设备备注与分组已保存。" : "无法保存更改，请检查输入内容。", !saved);
                if (saved) modal.Close();
            };
            body.Children.Add(saveBtn);
            modal.ShowDialog();
        }

        private string AskPartnerCodeDialog(out bool useLong, bool remembersLongCode)
        {
            StackPanel body;
            var modal = CreateGlassModal("验证对方设备", 440, 286, out body);
            var hint = MakeText("请输入伙伴设备（Windows 或 Android）提供的验证码。", 13, false, GlassTheme.Muted);
            hint.TextWrapping = TextWrapping.Wrap;
            hint.Margin = new Thickness(0, 0, 0, 12);
            body.Children.Add(hint);

            var pwdBox = new PasswordBox
            {
                MaxLength = 32,
                FontFamily = artFont,
                FontSize = 16,
                Foreground = GlassTheme.Ink,
                Background = Brushes.Transparent,
                BorderThickness = new Thickness(0),
                VerticalContentAlignment = VerticalAlignment.Center
            };
            body.Children.Add(WrapModalInput(pwdBox));

            var longSwitch = new GlassSwitch("使用长期验证码", false) { Margin = new Thickness(0, 12, 0, 6) };
            body.Children.Add(longSwitch);

            var saveNote = MakeText(remembersLongCode ? "勾选后，长期验证码将在连接成功后使用本机 DPAPI 加密记住。" : "使用对方已配置的长期验证码完成本次操作。", 12, false, GlassTheme.Subtle);
            saveNote.Margin = new Thickness(0, 0, 0, 16);
            body.Children.Add(saveNote);

            var actions = new Grid();
            actions.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            actions.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(10) });
            actions.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

            var okBtn = new GlassButton("继续连接", true, 18, 14) { Height = 38 };
            var cancelBtn = new GlassButton("取消", false, 18, 14) { Height = 38 };

            Action submit = delegate
            {
                string entered = pwdBox.Password;
                if (longSwitch.IsChecked ? ValidLongCode(entered) : ValidCode(entered))
                {
                    modal.DialogResult = true;
                    modal.Close();
                }
                else
                {
                    hint.Foreground = GlassTheme.Danger;
                    hint.Text = "请输入有效的" + (longSwitch.IsChecked ? "长期验证码（8 至 32 位字母或数字）。" : "临时验证码（6 至 32 位字母或数字）。");
                }
            };
            okBtn.Click += delegate { submit(); };
            cancelBtn.Click += delegate { modal.DialogResult = false; modal.Close(); };
            pwdBox.KeyDown += delegate(object s, KeyEventArgs e)
            {
                if (e.Key == Key.Enter) { e.Handled = true; submit(); }
            };

            Grid.SetColumn(okBtn, 0);
            Grid.SetColumn(cancelBtn, 2);
            actions.Children.Add(okBtn);
            actions.Children.Add(cancelBtn);
            body.Children.Add(actions);

            modal.ContentRendered += delegate { pwdBox.Focus(); };
            bool confirmed = modal.ShowDialog() == true;
            useLong = longSwitch.IsChecked;
            return confirmed ? pwdBox.Password : null;
        }

        private string AskNewLongCodeDialog()
        {
            StackPanel body;
            var modal = CreateGlassModal("设置长期验证码", 440, 326, out body);
            var hint = MakeText("设置 8 至 32 位英文字母或数字，将以 Argon2id 派生保存。", 13, false, GlassTheme.Muted);
            hint.TextWrapping = TextWrapping.Wrap;
            hint.Margin = new Thickness(0, 0, 0, 10);
            body.Children.Add(hint);

            var lbl1 = MakeText("新长期验证码", 12.5, true, GlassTheme.Ink);
            lbl1.Margin = new Thickness(0, 0, 0, 5);
            body.Children.Add(lbl1);
            var firstBox = new PasswordBox
            {
                MaxLength = 32,
                FontFamily = artFont,
                FontSize = 15.5,
                Foreground = GlassTheme.Ink,
                Background = Brushes.Transparent,
                BorderThickness = new Thickness(0),
                VerticalContentAlignment = VerticalAlignment.Center
            };
            body.Children.Add(WrapModalInput(firstBox));

            var lbl2 = MakeText("再次输入确认", 12.5, true, GlassTheme.Ink);
            lbl2.Margin = new Thickness(0, 10, 0, 5);
            body.Children.Add(lbl2);
            var secondBox = new PasswordBox
            {
                MaxLength = 32,
                FontFamily = artFont,
                FontSize = 15.5,
                Foreground = GlassTheme.Ink,
                Background = Brushes.Transparent,
                BorderThickness = new Thickness(0),
                VerticalContentAlignment = VerticalAlignment.Center
            };
            body.Children.Add(WrapModalInput(secondBox));

            var actions = new Grid { Margin = new Thickness(0, 18, 0, 0) };
            actions.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            actions.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(10) });
            actions.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

            var okBtn = new GlassButton("保存设置", true, 18, 14) { Height = 38 };
            var cancelBtn = new GlassButton("取消", false, 18, 14) { Height = 38 };

            Action submit = delegate
            {
                if (!ValidLongCode(firstBox.Password))
                {
                    hint.Foreground = GlassTheme.Danger;
                    hint.Text = "长期验证码需为 8 至 32 位英文字母或数字。";
                }
                else if (firstBox.Password != secondBox.Password)
                {
                    hint.Foreground = GlassTheme.Danger;
                    hint.Text = "两次输入的验证码不一致，请重新核对。";
                }
                else
                {
                    modal.DialogResult = true;
                    modal.Close();
                }
            };
            okBtn.Click += delegate { submit(); };
            cancelBtn.Click += delegate { modal.DialogResult = false; modal.Close(); };
            secondBox.KeyDown += delegate(object s, KeyEventArgs e)
            {
                if (e.Key == Key.Enter) { e.Handled = true; submit(); }
            };

            Grid.SetColumn(okBtn, 0);
            Grid.SetColumn(cancelBtn, 2);
            actions.Children.Add(okBtn);
            actions.Children.Add(cancelBtn);
            body.Children.Add(actions);

            modal.ContentRendered += delegate { firstBox.Focus(); };
            return modal.ShowDialog() == true ? firstBox.Password : null;
        }

        private async void ManageLongCode(bool clear)
        {
            if (updatingLong || listener != null) return;
            string code = null;
            if (clear)
            {
                if (MessageBox.Show(this, "关闭后，伙伴设备将不能再使用当前长期验证码连接本机。", "关闭长期验证码",
                    MessageBoxButton.OKCancel, MessageBoxImage.Question) != MessageBoxResult.OK)
                    return;
            }
            else
            {
                code = AskNewLongCodeDialog();
                if (code == null) return;
            }
            updatingLong = true;
            UpdateHostControls();
            SetHost(clear ? "正在关闭长期验证码…" : "正在派生并保存长期验证码…");
            bool success = false;
            try
            {
                ExtractHelper();
                success = await Task.Run(() => WriteLongCode(clear, code));
            }
            catch { }
            updatingLong = false;
            if (exiting) return;
            UpdateHostControls();
            SetHost(success ? (clear ? "长期验证码已关闭。" : "长期验证码已启用。") : "操作失败，请重试。", !success);
        }

        private bool WriteLongCode(bool clear, string code)
        {
            var info = new ProcessStartInfo(helperPath, (clear ? "clear-long " : "set-long ") + QuoteArgument(identityPath))
            {
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardInput = true
            };
            using (var process = Process.Start(info))
            {
                if (process == null) return false;
                if (!clear) process.StandardInput.WriteLine(code);
                process.StandardInput.Close();
                if (process.WaitForExit(15000)) return process.ExitCode == 0;
                StopProcess(process, false);
                return false;
            }
        }

        private void CopyTicket()
        {
            if (ticket == null)
            {
                SetHost("请先点击「允许连接本机」生成连接凭据。", true);
                return;
            }
            SetHost(TryCopy(ticket) ? "已复制本机连接凭据，请连同验证码发送给伙伴。" : "无法访问剪贴板，请重试。");
        }

        private void ShowTicketDialog()
        {
            string displayedTicket = ticket;
            if (displayedTicket == null) return;
            StackPanel body;
            var modal = CreateGlassModal("本机连接票据", 500, 268, out body);
            var status = MakeText("将下方连接票据和验证码分别发送给可信的 Windows 或 Android 伙伴。", 13, false, GlassTheme.Muted);
            status.Margin = new Thickness(0, 0, 0, 10);
            body.Children.Add(status);

            var box = new TextBox
            {
                Text = displayedTicket,
                IsReadOnly = true,
                TextWrapping = TextWrapping.Wrap,
                VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
                FontFamily = new FontFamily("Segoe UI Variable Text, Consolas, Microsoft YaHei UI"),
                FontSize = 12.5,
                Foreground = GlassTheme.Ink,
                Background = Brushes.Transparent,
                BorderThickness = new Thickness(0),
                Height = 88
            };
            var boxFrame = new Border
            {
                CornerRadius = new CornerRadius(15),
                Background = GlassTheme.GlassElevatedFill,
                BorderBrush = GlassTheme.WellBorder,
                BorderThickness = new Thickness(1),
                Padding = new Thickness(12, 8, 12, 8),
                Child = box
            };
            body.Children.Add(boxFrame);

            var actions = new Grid { Margin = new Thickness(0, 16, 0, 0) };
            actions.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            actions.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(10) });
            actions.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

            var copyBtn = new GlassButton("复制票据", true, 18, 14) { Height = 38 };
            copyBtn.Click += delegate
            {
                if (ticket != displayedTicket)
                {
                    status.Foreground = GlassTheme.Danger;
                    status.Text = "此连接票据已失效，请重新开放连接后查看。";
                }
                else
                {
                    status.Foreground = GlassTheme.Emerald;
                    status.Text = TryCopy(displayedTicket) ? "已复制本机连接票据到剪贴板。" : "无法复制，请手动全选复制。";
                }
            };
            var closeBtn = new GlassButton("关闭", false, 18, 14) { Height = 38 };
            closeBtn.Click += delegate { modal.Close(); };

            Grid.SetColumn(copyBtn, 0);
            Grid.SetColumn(closeBtn, 2);
            actions.Children.Add(copyBtn);
            actions.Children.Add(closeBtn);
            body.Children.Add(actions);

            modal.ShowDialog();
        }

        private void ShowSettingsDialog()
        {
            StackPanel body;
            var modal = CreateGlassModal("连接、接收与安全设置", 560, 660, out body);
            var desc = MakeText("选定接收目录后，开放本机连接时允许 Windows 或 Android 伙伴发送单个不超过 1 GiB 的文件（支持多文件批量发送、SHA-256 校验，同名文件自动重命名保存，不覆盖原文件）。", 13, false, GlassTheme.Muted);
            desc.TextWrapping = TextWrapping.Wrap;
            desc.Margin = new Thickness(0, 0, 0, 12);
            body.Children.Add(desc);

            var pathText = MakeText(receiveDirectory ?? "当前未选择接收目录（文件接收已关闭）", 13, true, receiveDirectory != null ? GlassTheme.Emerald : GlassTheme.Ink);
            pathText.TextTrimming = TextTrimming.CharacterEllipsis;
            pathText.VerticalAlignment = VerticalAlignment.Center;
            var pathWell = new Border
            {
                CornerRadius = new CornerRadius(15),
                Background = GlassTheme.GlassElevatedFill,
                BorderBrush = GlassTheme.WellBorder,
                BorderThickness = new Thickness(1),
                Height = 42,
                Padding = new Thickness(14, 0, 14, 0),
                Child = pathText
            };
            body.Children.Add(pathWell);

            var actions = new Grid { Margin = new Thickness(0, 14, 0, 12) };
            actions.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            actions.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(10) });
            actions.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

            var chooseBtn = new GlassButton("选择接收目录", true, 18, 13.5) { Height = 38 };
            chooseBtn.Click += delegate
            {
                using (var picker = new WinForms.FolderBrowserDialog { Description = "选择允许远端保存接收文件的目录", ShowNewFolderButton = true })
                {
                    if (receiveDirectory != null && Directory.Exists(receiveDirectory))
                        picker.SelectedPath = receiveDirectory;
                    if (picker.ShowDialog() != WinForms.DialogResult.OK) return;
                    receiveDirectory = picker.SelectedPath;
                    SavePreferences();
                    pathText.Text = receiveDirectory;
                    pathText.Foreground = GlassTheme.Emerald;
                    UpdateReceiveStatusLabel();
                }
            };

            var disableBtn = new GlassButton("关闭文件接收", false, 18, 13.5) { Height = 38 };
            disableBtn.Click += delegate
            {
                receiveDirectory = null;
                SavePreferences();
                pathText.Text = "当前未选择接收目录（文件接收已关闭）";
                pathText.Foreground = GlassTheme.Ink;
                UpdateReceiveStatusLabel();
                if (listener != null) StopListener();
            };

            Grid.SetColumn(chooseBtn, 0);
            Grid.SetColumn(disableBtn, 2);
            actions.Children.Add(chooseBtn);
            actions.Children.Add(disableBtn);
            body.Children.Add(actions);

            var clipNote = MakeText("远控剪贴板在同一条端到端加密 QUIC 流中双向同步文本内容，仅在已通过验证码认证后启用；关闭后远控期间不再读写本机剪贴板。", 12.5, false, GlassTheme.Muted);
            clipNote.TextWrapping = TextWrapping.Wrap;
            clipNote.Margin = new Thickness(0, 2, 0, 8);
            body.Children.Add(clipNote);
            body.Children.Add(clipboardSyncSwitch);

            var qualityNote = MakeText("画质档位决定视频码率起点（原画 / 超清 / 高清 / 均衡 / 流畅 / 省流），链路拥塞时仍自动降码率并保持 60 fps 以上帧率。", 12.5, false, GlassTheme.Muted);
            qualityNote.TextWrapping = TextWrapping.Wrap;
            qualityNote.Margin = new Thickness(0, 10, 0, 6);
            body.Children.Add(qualityNote);

            var qualityBtn = new GlassButton("画质档位：" + QualityLabel(quality), false, 18, 13.5) { Height = 38 };
            qualityBtn.Click += delegate
            {
                int next = (Array.IndexOf(QualityKeys, quality) + 1) % QualityKeys.Length;
                quality = QualityKeys[next];
                qualityBtn.Text = "画质档位：" + QualityLabel(quality);
                SavePreferences();
            };
            body.Children.Add(qualityBtn);

            var themeBtn = new GlassButton("外观主题：" + ThemeLabel(theme), false, 18, 13.5) { Height = 38, Margin = new Thickness(0, 8, 0, 0) };
            themeBtn.Click += delegate
            {
                int next = (Array.IndexOf(ThemeKeys, theme) + 1) % ThemeKeys.Length;
                theme = ThemeKeys[next];
                themeBtn.Text = "外观主题：" + ThemeLabel(theme);
                SavePreferences();
                ApplySelectedTheme();
            };
            body.Children.Add(themeBtn);

            var keymapBtn = new GlassButton("键位映射：" + KeymapNames[Math.Max(0, Array.IndexOf(KeymapKeys, keymap))], false, 18, 13.5) { Height = 38, Margin = new Thickness(0, 8, 0, 0) };
            keymapBtn.Click += delegate
            {
                int next = (Array.IndexOf(KeymapKeys, keymap) + 1) % KeymapKeys.Length;
                keymap = KeymapKeys[next];
                keymapBtn.Text = "键位映射：" + KeymapNames[next];
                SavePreferences();
            };
            body.Children.Add(keymapBtn);

            int screenCount = Math.Max(1, System.Windows.Forms.Screen.AllScreens.Length);
            var displayBtn = new GlassButton("采集显示器：" + (display ?? "0:0") + "（共 " + screenCount + " 屏）", false, 18, 13.5) { Height = 38, Margin = new Thickness(0, 8, 0, 0) };
            displayBtn.Click += delegate
            {
                string[] parts = (display ?? "0:0").Split(':');
                int parsed;
                int current = parts.Length > 1 && Int32.TryParse(parts[1], out parsed) ? parsed : 0;
                display = "0:" + ((current + 1) % screenCount);
                displayBtn.Text = "采集显示器：" + display + "（共 " + screenCount + " 屏）";
                SavePreferences();
            };
            body.Children.Add(displayBtn);
            body.Children.Add(audioSwitch);

            var secNote = MakeText("被控端安全：开启手动确认后，每次认证通过都需本机点击允许；信任已配对主控可免除确认。应用锁使用 SHA-256 加盐口令保护本地界面。", 12.5, false, GlassTheme.Muted);
            secNote.TextWrapping = TextWrapping.Wrap;
            secNote.Margin = new Thickness(0, 10, 0, 6);
            body.Children.Add(secNote);
            body.Children.Add(manualConfirmSwitch);
            body.Children.Add(trustPairedSwitch);

            var pinBtn = new GlassButton(String.IsNullOrEmpty(appPin) ? "应用锁：未启用（点击设置 PIN）" : "应用锁：已启用（点击关闭）",
                false, 18, 13.5) { Height = 38, Margin = new Thickness(0, 8, 0, 0) };
            pinBtn.Click += delegate
            {
                if (!String.IsNullOrEmpty(appPin))
                {
                    appPin = null;
                    SavePreferences();
                    pinBtn.Text = "应用锁：未启用（点击设置 PIN）";
                    SetClient("应用锁已关闭");
                    return;
                }
                StackPanel pinBody;
                var pinModal = CreateGlassModal("设置应用锁 PIN", 400, 232, out pinBody);
                pinBody.Children.Add(MakeText("请输入 4–12 位数字 PIN（仅保存加盐哈希，不保存明文）。", 12.5, false, GlassTheme.Muted));
                var pinBox = new System.Windows.Controls.PasswordBox
                {
                    MaxLength = 12, Margin = new Thickness(0, 10, 0, 0),
                    Foreground = GlassTheme.Ink, Background = GlassTheme.GlassElevatedFill,
                    BorderBrush = GlassTheme.WellBorder, VerticalContentAlignment = VerticalAlignment.Center
                };
                pinBody.Children.Add(WrapModalInput(pinBox));
                var pinSave = new GlassButton("启用应用锁", true, 18, 13.5) { Height = 36, Margin = new Thickness(0, 12, 0, 0) };
                pinSave.Click += delegate
                {
                    string pin = pinBox.Password.Trim();
                    if (pin.Length < 4 || !Regex.IsMatch(pin, @"\A[0-9]+\z"))
                    {
                        SetClient("PIN 需为 4–12 位数字。", true);
                        return;
                    }
                    appPin = HashPin(pin);
                    SavePreferences();
                    pinBtn.Text = "应用锁：已启用（点击关闭）";
                    SetClient("应用锁已启用");
                    pinModal.Close();
                };
                pinBody.Children.Add(pinSave);
                pinModal.ShowDialog();
            };
            body.Children.Add(pinBtn);

            var doneBtn = new GlassButton("完成", false, 18, 14) { Height = 36, Margin = new Thickness(0, 12, 0, 0) };
            doneBtn.Click += delegate { modal.Close(); };
            body.Children.Add(doneBtn);

            modal.ShowDialog();
        }

        private void UpdateReceiveStatusLabel()
        {
            bool active = receiveDirectory != null && Directory.Exists(receiveDirectory);
            receiveStatusLabel.Text = active ? "已开启目录接收" : "接收已关闭";
            receiveStatusLabel.Foreground = active ? GlassTheme.Emerald : GlassTheme.Muted;
        }

        private void UpdateHostControls()
        {
            bool active = listener != null;
            bool longEnabled = File.Exists(longPath);
            longStatusLabel.Text = longEnabled ? "已启用" : "未设置";
            longStatusLabel.Foreground = longEnabled ? GlassTheme.Emerald : GlassTheme.Muted;
            authMethodsLabel.Text = longEnabled ? "临时码 · 长期码" : "临时验证码";
            changeLongButton.Text = longEnabled ? "修改" : "设置";
            changeLongButton.IsEnabled = !active && !updatingLong;
            clearLongButton.IsEnabled = longEnabled && !active && !updatingLong;

            shareButton.IsEnabled = !updatingLong;
            shareButton.IsDanger = active;
            shareButton.Text = active ? "停止本机连接" : "允许连接本机";
            shareButton.RefreshAppearance();

            viewTicketButton.IsEnabled = ticket != null;
            copyHeaderButton.IsEnabled = ticket != null;
            localCodeField.IsReadOnly = active;
            regenerateButton.IsEnabled = !active;
            allowControlSwitch.IsEnabled = !active;
            emergencyBtn.Visibility = active ? Visibility.Visible : Visibility.Collapsed;
            UpdateReceiveStatusLabel();

            onlineSummary.Text = ticket != null ? "● 本机可连接" : active ? "◌ 正在准备" : "○ 本机未开放";
            onlineSummary.Foreground = ticket != null ? GlassTheme.Emerald : GlassTheme.Muted;
            railDot.Fill = ticket != null ? GlassTheme.Emerald : new SolidColorBrush(Color.FromRgb(176, 190, 206));

            footerLabel.Text = ticket != null
                ? (allowControlSwitch.IsChecked ? "本机已开放连接 · 允许伙伴远程操作" : "本机已开放连接 · 仅允许伙伴查看画面")
                : "本机连接未开放";
            tray.Text = ticket != null ? "NM Desktop · 本机连接已开放" : "NM Desktop";
        }

        private void UpdateClientControls()
        {
            bool ready = outgoing == null && !connecting;
            connectButton.IsEnabled = ready;
            watchButton.IsEnabled = ready;
            latencyButton.IsEnabled = ready;
            sendFileButton.IsEnabled = ready;
        }

        private void RefreshHistory()
        {
            recentList.Items.Clear();
            foreach (var entry in history.Entries)
            {
                recentList.Items.Add(CreateHistoryListItem(entry));
            }
            int count = history.Entries.Count;
            int onlineCount = 0;
            foreach (var item in history.Entries)
            {
                bool state;
                if (onlineStates.TryGetValue(item.Peer, out state) && state) onlineCount++;
            }
            recentEmptyState.Visibility = count == 0 ? Visibility.Visible : Visibility.Collapsed;
            recentList.Visibility = count > 0 ? Visibility.Visible : Visibility.Collapsed;
            knownDeviceLabel.Text = count == 0 ? "暂无连接记录"
                : ("已保存 " + count + " 台伙伴设备 · 在线 " + onlineCount);
            knownDeviceLabel.Foreground = onlineCount > 0 ? GlassTheme.Emerald : GlassTheme.Ink;
        }

        private ListBoxItem CreateHistoryListItem(RecentConnection entry)
        {
            string displayName = string.IsNullOrEmpty(entry.Name)
                ? ("设备 " + entry.Peer.Substring(0, 12) + "…")
                : entry.Name;
            string numberPart = string.IsNullOrEmpty(entry.Number) ? "未上报编号" : FormatDeviceId(entry.Number);
            string modePart = entry.Watch ? "观看模式" : "远程控制";
            string savedPart = entry.ProtectedCode != null ? " · 已记住长期码" : "";
            string subtitle = numberPart + "  ·  " + entry.Time.ToLocalTime().ToString("MM-dd HH:mm") + "  ·  " + modePart + savedPart;

            bool online;
            bool known = onlineStates.TryGetValue(entry.Peer, out online);
            var rowCard = new Border
            {
                CornerRadius = new CornerRadius(14),
                Background = GlassTheme.GlassElevatedFill,
                BorderBrush = online ? GlassTheme.Emerald : GlassTheme.SpecularBorder,
                BorderThickness = online ? new Thickness(1.6) : new Thickness(1),
                Padding = new Thickness(13, 9, 13, 9),
                Margin = new Thickness(0, 0, 0, 6)
            };

            var rowGrid = new Grid();
            rowGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            rowGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

            var meta = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
            var nameBlock = MakeText(displayName, 14, true, GlassTheme.Ink);
            nameBlock.TextTrimming = TextTrimming.CharacterEllipsis;
            var subBlock = MakeText(subtitle, 12, false, GlassTheme.Muted);
            Typography.SetNumeralAlignment(subBlock, FontNumeralAlignment.Tabular);
            subBlock.Margin = new Thickness(0, 2, 0, 0);
            meta.Children.Add(nameBlock);
            meta.Children.Add(subBlock);
            Grid.SetColumn(meta, 0);
            rowGrid.Children.Add(meta);

            var quickBtn = new GlassButton("重连", false, 13, 12) { Height = 28, VerticalAlignment = VerticalAlignment.Center };
            quickBtn.Click += delegate
            {
                recentList.SelectedItem = rowCard.Parent;
                OpenRecent();
            };
            var statusBadge = new Border
            {
                CornerRadius = new CornerRadius(10),
                Background = online ? GlassTheme.Emerald : GlassTheme.GlassWellFill,
                Padding = new Thickness(9, 3, 9, 3),
                Margin = new Thickness(0, 0, 0, 6),
                HorizontalAlignment = HorizontalAlignment.Right
            };
            statusBadge.Child = MakeText(online ? "● 在线" : (known ? "○ 离线" : "○ 检测中"),
                11, true, online ? Brushes.White : GlassTheme.Muted);
            var rightStack = new StackPanel { HorizontalAlignment = HorizontalAlignment.Right };
            rightStack.Children.Add(statusBadge);
            rightStack.Children.Add(quickBtn);
            Grid.SetColumn(rightStack, 1);
            rowGrid.Children.Add(rightStack);

            rowCard.Child = rowGrid;

            var item = new ListBoxItem
            {
                Tag = entry,
                Content = rowCard,
                Padding = new Thickness(0),
                Background = Brushes.Transparent,
                BorderThickness = new Thickness(0),
                HorizontalContentAlignment = HorizontalAlignment.Stretch
            };

            var menu = new ContextMenu { FontFamily = artFont };
            var remoteItem = new MenuItem { Header = "发起远程控制" };
            remoteItem.Click += delegate { recentList.SelectedItem = item; OpenRecent("remote"); };
            menu.Items.Add(remoteItem);

            var watchItem = new MenuItem { Header = "以观看模式连接" };
            watchItem.Click += delegate { recentList.SelectedItem = item; OpenRecent("watch"); };
            menu.Items.Add(watchItem);

            var fileItem = new MenuItem { Header = "发送文件到此设备" };
            fileItem.Click += delegate { recentList.SelectedItem = item; OpenRecent("send"); };
            menu.Items.Add(fileItem);

            menu.Items.Add(new Separator());
            var starItem = new MenuItem { Header = entry.Starred ? "取消星标常用" : "星标为常用设备" };
            starItem.Click += delegate
            {
                bool saved = history.SetMetadata(entry, entry.Note, !entry.Starred, entry.Group);
                RefreshHistory();
                SetClient(saved ? (entry.Starred ? "已取消星标。" : "已设为常用设备。") : "无法保存更改，请重试。", !saved);
            };
            menu.Items.Add(starItem);

            var metaItem = new MenuItem { Header = "编辑备注与分组…" };
            metaItem.Click += delegate { ShowDeviceMetadataDialog(entry); };
            menu.Items.Add(metaItem);

            if (entry.ProtectedCode != null)
            {
                menu.Items.Add(new Separator());
                var forgetItem = new MenuItem { Header = "清除已记住的长期验证码" };
                forgetItem.Click += delegate
                {
                    bool saved = history.ForgetCode(entry);
                    RefreshHistory();
                    SetClient(saved ? "已清除该伙伴设备保存的长期验证码。" : "无法保存更改，请重试。", !saved);
                };
                menu.Items.Add(forgetItem);
            }

            item.ContextMenu = menu;
            return item;
        }

        private void StopListener()
        {
            var process = listener;
            StopProcess(process, false);
            listener = null;
            ticket = null;
            UpdateHostControls();
            SetHost("本机暂未开放连接");
        }

        private static void StopProcess(Process process, bool wait, bool closeWindow = false)
        {
            if (process == null) return;
            try
            {
                if (closeWindow && !process.HasExited)
                {
                    process.Refresh();
                    if (process.CloseMainWindow() && process.WaitForExit(1500)) return;
                }
                if (!process.HasExited) process.Kill();
                if (wait) process.WaitForExit(1200);
            }
            catch { }
        }

        private void Ui(Action action)
        {
            if (exiting) return;
            try
            {
                if (Dispatcher.CheckAccess()) action();
                else Dispatcher.BeginInvoke(action);
            }
            catch { }
        }

        private void HideToTray()
        {
            ShowInTaskbar = false;
            Hide();
        }

        private void ShowWindowFromTray()
        {
            ShowInTaskbar = true;
            Show();
            if (WindowState == WindowState.Minimized) WindowState = WindowState.Normal;
            Activate();
        }
    }
}
