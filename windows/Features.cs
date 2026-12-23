using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Forms;
using System.Windows.Interop;

namespace NMDesktop
{
    internal sealed partial class MainWindow
    {
        private const int WM_HOTKEY = 0x0312;
        private const int HOTKEY_BOSS = 1;
        private const int HOTKEY_CURTAIN = 2;
        private const uint MOD_ALT = 0x0001;
        private const uint MOD_CONTROL = 0x0002;
        private const uint MOD_SHIFT = 0x0004;
        private const uint MOD_NOREPEAT = 0x4000;
        private const uint VK_B = 0x42;

        [DllImport("user32.dll")] private static extern bool RegisterHotKey(IntPtr hWnd, int id, uint modifiers, uint vk);
        [DllImport("user32.dll")] private static extern bool UnregisterHotKey(IntPtr hWnd, int id);

        private PrivacyCurtain curtain;
        private bool bossHidden;
        private Thread recorderThread;
        private volatile bool recording;
        private readonly object recorderLock = new object();
        private readonly List<Bitmap> recorderFrames = new List<Bitmap>();

        private void InitializeFeatures()
        {
            var helper = new WindowInteropHelper(this);
            var source = HwndSource.FromHwnd(helper.EnsureHandle());
            if (source == null) return;
            source.AddHook(FeatureWndProc);
            RegisterHotKey(helper.Handle, HOTKEY_BOSS, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_B);
            RegisterHotKey(helper.Handle, HOTKEY_CURTAIN, MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, VK_B);
        }

        private IntPtr FeatureWndProc(IntPtr hwnd, int msg, IntPtr wParam, IntPtr lParam, ref bool handled)
        {
            if (msg != WM_HOTKEY) return IntPtr.Zero;
            int id = wParam.ToInt32();
            if (id == HOTKEY_BOSS)
            {
                ToggleBossKey();
                handled = true;
            }
            else if (id == HOTKEY_CURTAIN)
            {
                TogglePrivacyCurtain();
                handled = true;
            }
            return IntPtr.Zero;
        }

        private void ToggleBossKey()
        {
            Ui(delegate
            {
                if (bossHidden)
                {
                    bossHidden = false;
                    Show();
                    WindowState = WindowState.Normal;
                    Activate();
                    SetClient("老板键已解除 · 窗口已恢复");
                }
                else
                {
                    bossHidden = true;
                    HideToTray();
                    SetClient("老板键已触发 · 所有窗口已隐藏（Ctrl+Alt+B 恢复）");
                }
            });
        }

        private void TogglePrivacyCurtain()
        {
            Ui(delegate
            {
                if (curtain != null)
                {
                    curtain.Close();
                    curtain = null;
                    SetClient("隐私防窥黑屏已关闭");
                }
                else
                {
                    curtain = new PrivacyCurtain();
                    curtain.Closed += delegate(object s, EventArgs e)
                    {
                        if (Object.ReferenceEquals(curtain, s)) curtain = null;
                    };
                    curtain.Show();
                    SetClient("隐私防窥黑屏已开启 · 本机画面已遮蔽（Ctrl+Alt+Shift+B 解除）");
                }
            });
        }

        private static string CaptureDirectory()
        {
            string dir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.MyPictures), "NMDesktop");
            Directory.CreateDirectory(dir);
            return dir;
        }

        private void CaptureScreenshot()
        {
            try
            {
                var bounds = Screen.PrimaryScreen.Bounds;
                using (var bitmap = new System.Drawing.Bitmap(bounds.Width, bounds.Height))
                using (var graphics = System.Drawing.Graphics.FromImage(bitmap))
                {
                    graphics.CopyFromScreen(bounds.Location, System.Drawing.Point.Empty, bounds.Size);
                    string file = Path.Combine(CaptureDirectory(), "NMdesk-" + DateTime.Now.ToString("yyyyMMdd-HHmmss") + ".png");
                    bitmap.Save(file, ImageFormat.Png);
                    SetClient("已保存屏幕截图：" + file);
                }
            }
            catch (Exception ex)
            {
                SetClient("截图失败：" + ex.Message, true);
            }
        }

        private void ToggleRecording()
        {
            if (recording)
            {
                recording = false;
                SetClient("正在编码录屏文件…");
                return;
            }
            lock (recorderLock) recorderFrames.Clear();
            recording = true;
            recorderThread = new Thread(RecordLoop);
            recorderThread.IsBackground = true;
            recorderThread.Start();
            SetClient("录屏已开始（再次点击停止，最长 60 秒）· Ctrl+Alt+Shift+B 可开启防窥黑屏");
        }

        private void RecordLoop()
        {
            DateTime start = DateTime.Now;
            try
            {
                while (recording && (DateTime.Now - start).TotalSeconds < 60 && recorderFrames.Count < 240)
                {
                    var bounds = Screen.PrimaryScreen.Bounds;
                    int width = Math.Min(bounds.Width, 960);
                    int height = Math.Max(1, bounds.Height * width / bounds.Width);
                    var scaled = new System.Drawing.Bitmap(width, height);
                    using (var g = System.Drawing.Graphics.FromImage(scaled))
                    using (var source = new System.Drawing.Bitmap(bounds.Width, bounds.Height))
                    {
                        using (var sg = System.Drawing.Graphics.FromImage(source))
                            sg.CopyFromScreen(bounds.Location, System.Drawing.Point.Empty, bounds.Size);
                        g.DrawImage(source, 0, 0, width, height);
                    }
                    lock (recorderLock) recorderFrames.Add(scaled);
                    Thread.Sleep(250);
                }
            }
            catch { }
            recording = false;
            string result;
            try { result = EncodeGif(); }
            catch (Exception ex) { Ui(delegate { SetClient("录屏编码失败：" + ex.Message, true); }); return; }
            Ui(delegate { SetClient(result); });
        }

        private string EncodeGif()
        {
            List<Bitmap> frames;
            lock (recorderLock)
            {
                if (recorderFrames.Count == 0) return "录屏已取消，未捕获到画面。";
                frames = new List<Bitmap>(recorderFrames);
                recorderFrames.Clear();
            }
            string file = Path.Combine(CaptureDirectory(), "NMdesk-rec-" + DateTime.Now.ToString("yyyyMMdd-HHmmss") + ".gif");
            ImageCodecInfo codec = null;
            foreach (var item in ImageCodecInfo.GetImageEncoders())
                if (item.MimeType == "image/gif") { codec = item; break; }
            if (codec == null) throw new InvalidOperationException("GIF encoder unavailable");
            using (var encoderParams = new EncoderParameters(1))
            using (var first = frames[0])
            {
                encoderParams.Param[0] = new EncoderParameter(System.Drawing.Imaging.Encoder.SaveFlag, (long)EncoderValue.MultiFrame);
                first.Save(file, codec, encoderParams);
                for (int i = 1; i < frames.Count; i++)
                {
                    using (var next = frames[i])
                    {
                        encoderParams.Param[0] = new EncoderParameter(System.Drawing.Imaging.Encoder.SaveFlag, (long)EncoderValue.FrameDimensionTime);
                        first.SaveAdd(next, encoderParams);
                    }
                }
                encoderParams.Param[0] = new EncoderParameter(System.Drawing.Imaging.Encoder.SaveFlag, (long)EncoderValue.Flush);
                first.SaveAdd(encoderParams);
            }
            return "录屏已保存：" + file + "（" + frames.Count + " 帧）";
        }

        protected override void OnClosed(EventArgs e)
        {
            recording = false;
            if (curtain != null) { try { curtain.Close(); } catch { } curtain = null; }
            var helper = new WindowInteropHelper(this);
            try { UnregisterHotKey(helper.Handle, HOTKEY_BOSS); } catch { }
            try { UnregisterHotKey(helper.Handle, HOTKEY_CURTAIN); } catch { }
            lock (recorderLock)
            {
                foreach (var frame in recorderFrames) frame.Dispose();
                recorderFrames.Clear();
            }
            base.OnClosed(e);
        }

        internal void BeginDeviceConnection(RecentConnection entry, string mode)
        {
            if (entry == null || entry.Ticket == null) return;
            foreach (object item in recentList.Items)
            {
                var box = item as ListBoxItem;
                if (box != null && Object.ReferenceEquals(box.Tag, entry))
                {
                    recentList.SelectedItem = box;
                    break;
                }
            }
            OpenRecent(mode);
        }

        private void ShowWorkbench(bool wallOnly)
        {
            var window = new WorkbenchWindow(this, history.Entries, wallOnly);
            window.Show();
        }

        private sealed class WorkbenchWindow : Window
        {
            private readonly MainWindow owner;
            private readonly IReadOnlyList<RecentConnection> entries;
            private readonly WrapPanel wall;
            private readonly TextBlock cpuText, memoryText, diskText, networkText;
            private readonly System.Windows.Threading.DispatcherTimer timer;
            private readonly System.Diagnostics.PerformanceCounter cpuCounter;
            private readonly System.Diagnostics.PerformanceCounter memCounter;
            private int columns = 3;
            private bool wallOnly;

            public WorkbenchWindow(MainWindow owner, IReadOnlyList<RecentConnection> entries, bool wallOnly)
            {
                this.owner = owner;
                this.entries = entries;
                this.wallOnly = wallOnly;
                Title = wallOnly ? "NM Desktop 屏幕墙" : "NM Desktop 全景工作台";
                Width = 920; Height = 620;
                WindowStartupLocation = WindowStartupLocation.CenterOwner;
                Owner = owner;
                Background = GlassTheme.WindowCanvas;

                cpuCounter = new System.Diagnostics.PerformanceCounter("Processor", "% Processor Time", "_Total");
                cpuCounter.NextValue();
                memCounter = new System.Diagnostics.PerformanceCounter("Memory", "% Committed Bytes In Use");
                memCounter.NextValue();

                var root = new DockPanel { Margin = new Thickness(16) };
                var bar = new StackPanel { Orientation = System.Windows.Controls.Orientation.Horizontal, Margin = new Thickness(0, 0, 0, 12) };
                bar.Children.Add(new TextBlock { Text = wallOnly ? "多设备监看" : "本机实时状态", FontSize = 16, FontWeight = FontWeights.SemiBold, Foreground = GlassTheme.Ink, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0, 0, 14, 0) });
                if (!wallOnly)
                {
                    cpuText = MakeStat(bar);
                    memoryText = MakeStat(bar);
                    diskText = MakeStat(bar);
                    networkText = MakeStat(bar);
                }
                else { cpuText = memoryText = diskText = networkText = null; }

                var gridBtn = new GlassButton("2×2", false, 14, 12) { Height = 30, Margin = new Thickness(6, 0, 4, 0), Padding = new Thickness(10, 0, 10, 0) };
                gridBtn.Click += delegate { columns = 2; RenderWall(); };
                bar.Children.Add(gridBtn);
                var gridBtn3 = new GlassButton("3×3", false, 14, 12) { Height = 30, Margin = new Thickness(0, 0, 4, 0), Padding = new Thickness(10, 0, 10, 0) };
                gridBtn3.Click += delegate { columns = 3; RenderWall(); };
                bar.Children.Add(gridBtn3);
                var gridBtn4 = new GlassButton("4×4", false, 14, 12) { Height = 30, Margin = new Thickness(0, 0, 8, 0), Padding = new Thickness(10, 0, 10, 0) };
                gridBtn4.Click += delegate { columns = 4; RenderWall(); };
                bar.Children.Add(gridBtn4);
                var refreshBtn = new GlassButton("刷新", false, 14, 12) { Height = 30, Padding = new Thickness(12, 0, 12, 0) };
                refreshBtn.Click += delegate { RenderWall(); };
                bar.Children.Add(refreshBtn);
                DockPanel.SetDock(bar, Dock.Top);
                root.Children.Add(bar);

                var scroll = new ScrollViewer { VerticalScrollBarVisibility = ScrollBarVisibility.Auto };
                wall = new WrapPanel { Orientation = System.Windows.Controls.Orientation.Horizontal };
                scroll.Content = wall;
                root.Children.Add(scroll);
                Content = root;

                RenderWall();
                timer = new System.Windows.Threading.DispatcherTimer { Interval = TimeSpan.FromSeconds(2) };
                timer.Tick += delegate(object s, EventArgs e)
                {
                    if (!wallOnly) UpdateStats();
                    RenderWall();
                };
                timer.Start();
                Closed += delegate(object s, EventArgs e) { timer.Stop(); cpuCounter.Dispose(); memCounter.Dispose(); };
            }

            private static TextBlock MakeStat(StackPanel bar)
            {
                var block = new TextBlock { FontSize = 12, Foreground = GlassTheme.Muted, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0, 0, 14, 0) };
                bar.Children.Add(block);
                return block;
            }

            private void UpdateStats()
            {
                try
                {
                    double cpu = cpuCounter.NextValue();
                    double usedPct = memCounter.NextValue();
                    var drive = new System.IO.DriveInfo(System.IO.Path.GetPathRoot(Environment.SystemDirectory));
                    double freeGb = drive.IsReady ? drive.AvailableFreeSpace / (1024.0 * 1024 * 1024) : 0;
                    cpuText.Text = "CPU " + Math.Round(cpu) + "%";
                    memoryText.Text = "内存 " + Math.Round(usedPct) + "%";
                    diskText.Text = "磁盘可用 " + Math.Round(freeGb) + " GiB";
                    networkText.Text = "链路 " + (owner.ticket != null ? "开放中" : "待机");
                }
                catch { }
            }

            private void RenderWall()
            {
                wall.Children.Clear();
                double cardWidth = Math.Max(180, (ActualWidth - 48) / Math.Max(2, columns) - 12);
                double cardHeight = cardWidth * 0.62;
                if (entries.Count == 0)
                {
                    wall.Children.Add(new TextBlock
                    {
                        Text = "暂无最近连接设备。建立一次加密连接后，设备将出现在此屏幕墙中。",
                        Foreground = GlassTheme.Muted, FontSize = 13, Margin = new Thickness(12)
                    });
                    return;
                }
                foreach (var entry in entries)
                {
                    var card = new Border
                    {
                        Width = cardWidth, Height = cardHeight, CornerRadius = new CornerRadius(14),
                        Background = GlassTheme.GlassElevatedFill, BorderBrush = GlassTheme.SpecularBorder,
                        BorderThickness = new Thickness(1), Margin = new Thickness(6), Padding = new Thickness(12),
                        Cursor = System.Windows.Input.Cursors.Hand
                    };
                    var stack = new StackPanel();
                    var title = new TextBlock
                    {
                        Text = (entry.Starred ? "★ " : "") + (String.IsNullOrEmpty(entry.Name) ? "伙伴设备" : entry.Name),
                        FontSize = 13.5, FontWeight = FontWeights.SemiBold, Foreground = GlassTheme.Ink,
                        TextTrimming = TextTrimming.CharacterEllipsis
                    };
                    stack.Children.Add(title);
                    if (!String.IsNullOrEmpty(entry.Number))
                        stack.Children.Add(new TextBlock { Text = "设备 ID " + entry.Number, FontSize = 12, Foreground = GlassTheme.Muted, Margin = new Thickness(0, 3, 0, 0) });
                    if (!String.IsNullOrEmpty(entry.Note))
                        stack.Children.Add(new TextBlock { Text = entry.Note, FontSize = 11.5, Foreground = GlassTheme.Subtle, TextTrimming = TextTrimming.CharacterEllipsis, Margin = new Thickness(0, 2, 0, 0) });
                    if (!String.IsNullOrEmpty(entry.Group))
                        stack.Children.Add(new TextBlock { Text = "#" + entry.Group, FontSize = 11.5, Foreground = GlassTheme.Accent, Margin = new Thickness(0, 2, 0, 0) });
                    stack.Children.Add(new TextBlock
                    {
                        Text = entry.Watch ? "观看模式" : "远控会话",
                        FontSize = 11.5, Foreground = GlassTheme.Emerald, Margin = new Thickness(0, 6, 0, 0)
                    });
                    stack.Children.Add(new TextBlock
                    {
                        Text = "上次连接 " + entry.Time.ToLocalTime().ToString("MM-dd HH:mm"),
                        FontSize = 11.5, Foreground = GlassTheme.Subtle, Margin = new Thickness(0, 2, 0, 0)
                    });
                    card.Child = stack;
                    card.MouseLeftButtonUp += delegate(object s, System.Windows.Input.MouseButtonEventArgs e)
                    {
                        Close();
                        owner.BeginDeviceConnection(entry, "remote");
                    };
                    wall.Children.Add(card);
                }
            }
        }

        private string ProfileDirectory { get { return System.IO.Path.GetDirectoryName(identityPath); } }

        private void HandleConsentRequest(string peer)
        {
            if (String.IsNullOrEmpty(peer) || !Regex.IsMatch(peer, "\\A[0-9a-fA-F]{64}\\z")) return;
            string dir = ProfileDirectory;
            if (!File.Exists(System.IO.Path.Combine(dir, "pending", peer))) return;
            var answer = System.Windows.MessageBox.Show(this,
                "伙伴设备 " + peer.Substring(0, 12) + "… 已通过验证码认证，请求接入本机。\n\n是否允许本次连接？",
                "NM Desktop · 连接确认", System.Windows.MessageBoxButton.YesNo,
                System.Windows.MessageBoxImage.Question);
            try
            {
                string target = answer == System.Windows.MessageBoxResult.Yes ? "allow" : "deny";
                Directory.CreateDirectory(System.IO.Path.Combine(dir, target));
                File.WriteAllText(System.IO.Path.Combine(dir, target, peer), peer);
                SetHost(answer == System.Windows.MessageBoxResult.Yes
                    ? "已允许伙伴 " + peer.Substring(0, 12) + "… 接入"
                    : "已拒绝伙伴接入", answer != System.Windows.MessageBoxResult.Yes);
            }
            catch (Exception ex) { SetHost("无法写入确认结果：" + ex.Message, true); }
        }

        private void ShowLanDiscovery()
        {
            try
            {
                ExtractHelper();
                var psi = new System.Diagnostics.ProcessStartInfo(helperPath, "discover")
                {
                    UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true,
                    StandardOutputEncoding = System.Text.Encoding.UTF8
                };
                using (var proc = System.Diagnostics.Process.Start(psi))
                {
                    string output = proc.StandardOutput.ReadToEnd();
                    proc.WaitForExit(4000);
                    var lines = new List<string>();
                    foreach (string line in output.Split('\n'))
                    {
                        if (!line.StartsWith("Discovered: ")) continue;
                        string[] fields = line.Substring("Discovered: ".Length).Trim().Split('|');
                        if (fields.Length < 4) continue;
                        lines.Add((String.IsNullOrEmpty(fields[2]) ? "局域网设备" : fields[2])
                            + "  ·  设备 ID " + fields[1] + "  ·  " + fields[0]);
                    }
                    ShowInfoModal("局域网自动发现", lines.Count == 0
                        ? "未发现开放连接的 NM Desktop 设备（需对方开启「允许连接本机」且处于同一广播域）。"
                        : String.Join("\n", lines.ToArray()), lines.Count == 0);
                }
            }
            catch (Exception ex) { SetClient("局域网发现失败：" + ex.Message, true); }
        }

        private void ShowTrustedPeers()
        {
            string path = System.IO.Path.Combine(ProfileDirectory, "trusted-peers.txt");
            var peers = new List<string>();
            if (File.Exists(path))
                foreach (string line in File.ReadAllLines(path))
                    if (Regex.IsMatch(line.Trim(), "\\A[0-9a-fA-F]{64}\\z")) peers.Add(line.Trim());
            StackPanel body;
            var modal = CreateGlassModal("信任主控列表", 520, 340, out body);
            body.Children.Add(MakeText("信任主控可在开启「接入前需本机手动确认」后免除确认。", 12.5, false, GlassTheme.Muted));
            if (peers.Count == 0) body.Children.Add(MakeText("暂无信任主控。", 13, true, GlassTheme.Muted));
            foreach (string peer in peers)
            {
                var row = new StackPanel { Orientation = System.Windows.Controls.Orientation.Horizontal, Margin = new Thickness(0, 8, 0, 0) };
                row.Children.Add(new TextBlock { Text = peer.Substring(0, 16) + "…" + peer.Substring(48), FontSize = 12.5, Foreground = GlassTheme.Ink, VerticalAlignment = VerticalAlignment.Center, Width = 300 });
                var remove = new GlassButton("移除", false, 14, 12) { Height = 28, Padding = new Thickness(10, 0, 10, 0) };
                string captured = peer;
                remove.Click += delegate
                {
                    var kept = new List<string>();
                    foreach (string item in File.Exists(path) ? File.ReadAllLines(path) : new string[0])
                        if (!item.Trim().Equals(captured, StringComparison.OrdinalIgnoreCase)) kept.Add(item.Trim());
                    File.WriteAllLines(path, kept.ToArray());
                    SetClient("已移除信任主控 " + captured.Substring(0, 12) + "…");
                    modal.Close();
                };
                row.Children.Add(remove);
                body.Children.Add(row);
            }
            var done = new GlassButton("完成", false, 18, 14) { Height = 34, Margin = new Thickness(0, 14, 0, 0) };
            done.Click += delegate { modal.Close(); };
            body.Children.Add(done);
            modal.ShowDialog();
        }

        private void ShowInfoModal(string title, string message, bool muted)
        {
            StackPanel body;
            var modal = CreateGlassModal(title, 560, 320, out body);
            var text = MakeText(message, 13, false, muted ? GlassTheme.Muted : GlassTheme.Ink);
            text.TextWrapping = TextWrapping.Wrap;
            body.Children.Add(text);
            var done = new GlassButton("完成", false, 18, 14) { Height = 34, Margin = new Thickness(0, 16, 0, 0) };
            done.Click += delegate { modal.Close(); };
            body.Children.Add(done);
            modal.ShowDialog();
        }

        private void ShowRemoteTerminal()
        {
            var dialog = new RemoteTerminalDialog(this, helperPath, identityPath, partnerTicketField.Text.Trim());
            dialog.Show();
        }

        private void ShowToolbox()
        {
            StackPanel body;
            var modal = CreateGlassModal("工具箱 · 全阶段高级能力", 600, 520, out body);
            var info = MakeText(
                "以下能力全部复用端到端加密 Iroh QUIC 会话或独立加密隧道：\n" +
                "· 远程终端：顶栏「终端」，打开交互 Shell（支持断线重连与审计）\n" +
                "· 端口转发：session.exe forward <identity> <ticket> <remote-host> <remote-port>\n" +
                "· SOCKS5 代理：session.exe proxy <identity> <ticket> <local-port>\n" +
                "· 系统命令：session.exe sys <identity> <ticket> lock|wol|shutdown|reboot|sleep [mac]\n" +
                "· 动态安全码：session.exe totp <identity>（RFC 6238 HMAC-SHA256）\n" +
                "· MCP AI 网关：session.exe mcp（JSON-RPC 2.0 stdio，12 个 nm_* 工具，支持观察模式与暂停）\n" +
                "· 加密配置同步：session.exe sync-export|sync-import <identity> <passphrase> <file>\n" +
                "· 自建盲中继：nm-relay（NM_RELAY_SECRET=... nm-relay.exe，支持 --gen-share）\n" +
                "· 无线副屏 / 跨平台守护端：agent.exe 与 second_screen 协议模块\n" +
                "· 签名热更新：Ed25519 清单校验 + SHA-256 + 启动看门狗自动回滚\n" +
                "· 安全审计：本机配置目录 audit.jsonl；关机/重启/休眠需 NMDESK_POWER=1。",
                12, false, GlassTheme.Muted);
            info.TextWrapping = TextWrapping.Wrap;
            body.Children.Add(info);

            var totpBtn = new GlassButton("生成 TOTP 动态安全码", false, 18, 13.5) { Height = 38, Margin = new Thickness(0, 14, 0, 8) };
            totpBtn.Click += delegate
            {
                try
                {
                    var psi = new System.Diagnostics.ProcessStartInfo(helperPath, "totp " + QuoteArgument(identityPath))
                    {
                        UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true,
                        StandardOutputEncoding = System.Text.Encoding.UTF8
                    };
                    using (var proc = System.Diagnostics.Process.Start(psi))
                    {
                        string output = proc.StandardOutput.ReadToEnd();
                        proc.WaitForExit(5000);
                        SetClient(output.Trim());
                    }
                }
                catch (Exception ex) { SetClient("生成动态码失败：" + ex.Message, true); }
            };
            body.Children.Add(totpBtn);

            var auditBtn = new GlassButton("打开安全审计日志", false, 18, 13.5) { Height = 38, Margin = new Thickness(0, 0, 0, 8) };
            auditBtn.Click += delegate
            {
                try
                {
                    string path = System.IO.Path.Combine(System.IO.Path.GetDirectoryName(identityPath), "audit.jsonl");
                    if (!File.Exists(path)) { SetClient("暂无审计日志。"); return; }
                    System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(path) { UseShellExecute = true });
                }
                catch (Exception ex) { SetClient("无法打开审计日志：" + ex.Message, true); }
            };
            body.Children.Add(auditBtn);
            AddToolboxButtons(body);

            var done = new GlassButton("完成", false, 18, 14) { Height = 36, Margin = new Thickness(0, 10, 0, 0) };
            done.Click += delegate { modal.Close(); };
            body.Children.Add(done);
            modal.ShowDialog();
        }

        private void AddToolboxButtons(StackPanel body)
        {
            var discoverBtn = new GlassButton("扫描局域网设备", false, 18, 13.5) { Height = 38, Margin = new Thickness(0, 8, 0, 6) };
            discoverBtn.Click += delegate { ShowLanDiscovery(); };
            body.Children.Add(discoverBtn);

            var trustedBtn = new GlassButton("管理信任主控", false, 18, 13.5) { Height = 38, Margin = new Thickness(0, 0, 0, 6) };
            trustedBtn.Click += delegate { ShowTrustedPeers(); };
            body.Children.Add(trustedBtn);

            var updateBtn = new GlassButton("检查更新与官方公告", false, 18, 13.5) { Height = 38, Margin = new Thickness(0, 0, 0, 6) };
            updateBtn.Click += delegate { CheckForUpdates(); };
            body.Children.Add(updateBtn);

            var keymapBtn = new GlassButton("键位映射说明", false, 18, 13.5) { Height = 38, Margin = new Thickness(0, 0, 0, 6) };
            keymapBtn.Click += delegate
            {
                ShowInfoModal("键位映射与系统快捷键",
                    "智能混合：Mac 的 Command 键映射为 Ctrl（复制/粘贴/撤销等编辑快捷键更自然）\n" +
                    "严格直通：所有按键原样发送\n" +
                    "全互换：Command 与 Ctrl 完全互换\n\n" +
                    "系统快捷键（Ctrl+Alt+Del、Alt+Tab、Win、Esc）由远控输入层按扫描码直接注入，可在远控窗口中直接按键触发。",
                    false);
            };
            body.Children.Add(keymapBtn);
        }

        private void CheckForUpdates()
        {
            string url = Environment.GetEnvironmentVariable("NMDESK_ANNOUNCE_URL");
            if (!String.IsNullOrEmpty(url) && !url.StartsWith("https://", StringComparison.OrdinalIgnoreCase))
            {
                ShowInfoModal("版本与公告", "公告源必须使用 https:// 地址。", true);
                return;
            }
            if (String.IsNullOrEmpty(url))
            {
                ShowInfoModal("版本与公告",
                    "当前版本：NM Desktop 0.2.1\n\n未配置公告源。设置环境变量 NMDESK_ANNOUNCE_URL 后，可在此拉取官方公告与更新日志；签名热更新由 ota 模块校验 Ed25519 清单后应用。",
                    false);
                return;
            }
            try
            {
                using (var client = new System.Net.WebClient())
                {
                    client.Encoding = System.Text.Encoding.UTF8;
                    client.Headers.Add("User-Agent", "NMDesktop/0.2.1");
                    string text = client.DownloadString(url);
                    ShowInfoModal("版本与公告", text.Length > 4000 ? text.Substring(0, 4000) : text, false);
                }
            }
            catch (Exception ex) { ShowInfoModal("版本与公告", "拉取失败：" + ex.Message, true); }
        }

        private sealed class RemoteTerminalDialog : Window
        {
            private System.Diagnostics.Process activeProcess;
            private readonly System.Windows.Controls.TextBox input;
            private readonly System.Windows.Controls.TextBlock output;

            public RemoteTerminalDialog(Window owner, string helper, string identity, string ticket)
            {
                Title = "NM Desktop 远程终端";
                Width = 720; Height = 480;
                WindowStartupLocation = WindowStartupLocation.CenterOwner;
                Owner = owner;
                Background = GlassTheme.WindowCanvas;

                var root = new System.Windows.Controls.DockPanel { Margin = new Thickness(14) };
                var bar = new System.Windows.Controls.StackPanel { Orientation = System.Windows.Controls.Orientation.Horizontal, Margin = new Thickness(0, 0, 0, 10) };
                bar.Children.Add(new System.Windows.Controls.TextBlock { Text = "连接凭据", Foreground = GlassTheme.Muted, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0, 0, 8, 0) });
                var ticketBox = new System.Windows.Controls.TextBox
                {
                    Text = ticket, Width = 420, FontFamily = owner.FontFamily, FontSize = 13,
                    Foreground = GlassTheme.Ink, Background = GlassTheme.GlassElevatedFill,
                    BorderBrush = GlassTheme.WellBorder, Padding = new Thickness(8, 6, 8, 6)
                };
                bar.Children.Add(ticketBox);
                var codeBox = new System.Windows.Controls.PasswordBox
                {
                    Width = 130, Margin = new Thickness(8, 0, 8, 0),
                    Foreground = GlassTheme.Ink, Background = GlassTheme.GlassElevatedFill,
                    BorderBrush = GlassTheme.WellBorder, VerticalContentAlignment = VerticalAlignment.Center
                };
                bar.Children.Add(codeBox);
                var startBtn = new GlassButton("连接终端", true, 14, 13) { Height = 32, Padding = new Thickness(14, 0, 14, 0) };
                bar.Children.Add(startBtn);
                System.Windows.Controls.DockPanel.SetDock(bar, System.Windows.Controls.Dock.Top);
                root.Children.Add(bar);

                output = new System.Windows.Controls.TextBlock
                {
                    FontFamily = new System.Windows.Media.FontFamily("Consolas"),
                    FontSize = 12.5, Foreground = GlassTheme.Ink, TextWrapping = TextWrapping.Wrap,
                    Background = GlassTheme.GlassWellFill, Padding = new Thickness(10)
                };
                var scroll = new System.Windows.Controls.ScrollViewer { Content = output };
                System.Windows.Controls.DockPanel.SetDock(scroll, System.Windows.Controls.Dock.Top);
                root.Children.Add(scroll);
                scrollViewer = scroll;

                input = new System.Windows.Controls.TextBox
                {
                    FontFamily = new System.Windows.Media.FontFamily("Consolas"), FontSize = 13,
                    Foreground = GlassTheme.Ink, Background = GlassTheme.GlassElevatedFill,
                    BorderBrush = GlassTheme.WellBorder, Padding = new Thickness(8, 6, 8, 6),
                    Margin = new Thickness(0, 10, 0, 0)
                };
                System.Windows.Controls.DockPanel.SetDock(input, System.Windows.Controls.Dock.Bottom);
                root.Children.Add(input);
                Content = root;

                startBtn.Click += delegate
                {
                    if (activeProcess != null && !activeProcess.HasExited) return;
                    string target = ticketBox.Text.Trim();
                    string code = codeBox.Password.Trim();
                    if (target.Length == 0 || code.Length < 6) { Append("请输入连接凭据与至少 6 位验证码。\n"); return; }
                    var psi = new System.Diagnostics.ProcessStartInfo(helper, "term " + QuoteArgument(identity) + " " + QuoteArgument(target))
                    {
                        UseShellExecute = false, CreateNoWindow = true, RedirectStandardInput = true,
                        RedirectStandardOutput = true, RedirectStandardError = true,
                        StandardOutputEncoding = System.Text.Encoding.UTF8,
                        StandardErrorEncoding = System.Text.Encoding.UTF8
                    };
                    var proc = System.Diagnostics.Process.Start(psi);
                    activeProcess = proc;
                    proc.OutputDataReceived += delegate(object s, System.Diagnostics.DataReceivedEventArgs e)
                    {
                        if (e.Data != null) Dispatcher.BeginInvoke(new Action(() => Append(e.Data + "\n")));
                    };
                    proc.ErrorDataReceived += delegate(object s, System.Diagnostics.DataReceivedEventArgs e)
                    {
                        if (e.Data != null) Dispatcher.BeginInvoke(new Action(() => Append("[err] " + e.Data + "\n")));
                    };
                    proc.Exited += delegate(object s, EventArgs e)
                    {
                        Dispatcher.BeginInvoke(new Action(() => Append("[终端会话已结束]\n")));
                    };
                    proc.EnableRaisingEvents = true;
                    proc.BeginOutputReadLine();
                    proc.BeginErrorReadLine();
                    proc.StandardInput.WriteLine(code);
                    proc.StandardInput.Flush();
                    input.Focus();
                    startBtn.Text = "重新连接";
                };
                input.KeyDown += delegate(object s, System.Windows.Input.KeyEventArgs e)
                {
                    if (e.Key != System.Windows.Input.Key.Enter) return;
                    e.Handled = true;
                    string line = input.Text + "\n";
                    input.Text = "";
                    if (activeProcess != null && !activeProcess.HasExited)
                    {
                        try
                        {
                            activeProcess.StandardInput.Write(line);
                            activeProcess.StandardInput.Flush();
                            Append("> " + line);
                        }
                        catch { Append("[输入通道已关闭]\n"); }
                    }
                    else Append("[请先点击连接终端]\n");
                };
                Closed += delegate(object s, EventArgs e)
                {
                    try { if (activeProcess != null && !activeProcess.HasExited) activeProcess.Kill(); } catch { }
                };
            }

            private void Append(string text)
            {
                output.Text += text;
                if (output.Text.Length > 65536) output.Text = output.Text.Substring(output.Text.Length - 65536);
                scrollViewer.ScrollToEnd();
            }

            private System.Windows.Controls.ScrollViewer scrollViewer;
        }

        private sealed class PrivacyCurtain : Window
        {
            public PrivacyCurtain()
            {
                WindowStyle = WindowStyle.None;
                ResizeMode = ResizeMode.NoResize;
                Topmost = true;
                ShowInTaskbar = false;
                Background = System.Windows.Media.Brushes.Black;
                Cursor = System.Windows.Input.Cursors.None;
                var bounds = System.Windows.Forms.SystemInformation.VirtualScreen;
                Left = bounds.Left;
                Top = bounds.Top;
                Width = bounds.Width;
                Height = bounds.Height;
                MouseLeftButtonDown += delegate(object s, System.Windows.Input.MouseButtonEventArgs e)
                {
                    var window = s as Window;
                    if (window != null) window.Close();
                };
            }
        }
    }
}
