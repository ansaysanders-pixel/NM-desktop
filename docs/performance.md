# 远程会话性能目标

目标是在实际支持硬件编码与解码的设备上，提供 1920×1080、60 fps 的远程画面，并尽可能降低从输入到画面更新的延迟。

## Windows 本机验收

在同一台 Windows 电脑上启动两个独立进程，发送端生成每帧变化的 1920×1080 画面。帧经过实际 H.264 编码、认证、QUIC 可靠流和 Windows 观看窗口。按观看端成功提交绘制的帧计数，预热后的 15.60 秒内平均 90.01 fps，最慢的一秒为 89.76 fps，GPU 路径全程启用。

本机验收记录应用绘制帧率。静止桌面按需刷新关键帧。窗口标题分别显示绘制、解码和接收帧率。

复跑 Windows 验收（窗口需要保持可见）：

```powershell
python .\core-net\scripts\check_fps.py --fps 90 --seconds 25 --minimum 60
```

脚本要求预热后每个约一秒的采样都达到门槛，并检查 Windows GPU 路径保持启用。默认使用 `core-net\target\release\session.exe`，通过 Windows 构建脚本生成。

停流测试保留控制连接，先暂停发送 3.2 秒，再模拟超过 6 秒的停流。两种情况下分别检查原会话恢复和自动重连，并验证恢复后持续绘制达到 60 fps。

```powershell
python .\core-net\scripts\check_stability.py silence reconnect
```

UDP 丢包测试使用 `bench-proxy` Cargo 功能构建测试辅助程序。测试把双方限制在本机 UDP 代理上，加入约 12 ms 的往返延迟，并丢弃每第 100 个下行 UDP 包。

```powershell
cargo build --release --manifest-path core-net\Cargo.toml --bin session --features bench-proxy
python .\core-net\scripts\check_stability.py loss
```

## 媒体与传输

- Windows 使用 DXGI Desktop Duplication 与硬件视频编码。采集端根据显示模式和编码器能力选择帧率，上限 120 fps；超过 1080p 的桌面等比例缩放。Windows 观看端优先使用 D3D11 解码与渲染，失败时切换到软件路径并等待关键帧。Android 使用 MediaProjection 和 MediaCodec Surface。D3D11 接入方式参照 [Microsoft 的 Media Foundation 解码文档](https://learn.microsoft.com/en-us/windows/desktop/medfound/supporting-direct3d-11-video-decoding-in-media-foundation)。
- 尽量减少采集、编码、网络与显示之间的帧缓存。编码器采用低延迟配置，避免 B 帧及过长的编码重排序。拥塞时只降低码率：发送端的自适应档位把帧率下限定为 60 fps，超出 60 fps 的高刷新率桌面会先退回 60 fps。
- 被控端保持恒定帧节奏：桌面没有变化时按目标帧率重复上一帧（编码为极小的跳过帧），因此观看端帧率不会掉到 0，静止桌面也能保持 60 fps。编码器输入最多允许两帧在途，避免硬件编码器内部排队导致延迟上升或卡死。
- 桌面采集具备自愈能力：`AcquireNextFrame` 在部分驱动上会长时间阻塞，采集线程由看门狗监控（1.5 秒无进展即重建管线），重建失败时改用 GDI 采集继续送帧；桌面完全静止导致桌面复制没有任何输出时，用 GDI 取首帧。GDI 采集每 80 ms 取一次画面，其余时间重复上一帧。
- 视频帧采用有边界的发送和接收队列，避免排队造成画面持续落后。丢弃依赖帧时必须处理解码参考关系，并按需请求关键帧；不能简单地随机丢弃任意视频包。
- 新版 Windows 两端通过独立的 QUIC 流发送 H.264 和键鼠输入。视频流通过包重传恢复短时丢包；未确认帧超过 800 ms 或 48 帧时重置视频流，由新关键帧恢复。在兼容旧版时使用原有数据报格式。
- 观看端在 2 秒没有新帧时请求关键帧，15 秒（Windows 10 秒）仍无进展才重连；连接本身关闭时立即重连。可选输入能力（鼠标滚轮）通过头部能力字节协商，观看端只在被控端声明后发送，旧版被控端不会因为未知控制标签而中断会话。
- 记录直连或中转路径，路径改变后重新测量；优先利用可用直连路径。中转回退与 NAT 穿透成功率需要在实际网络验证。

## 测量与验收

在 Windows 到 Windows、Android 到 Windows、Windows 到 Android 三条路径分别进行测试。至少记录 1080p 稳定输入时的采集帧率、编码帧率、解码帧率、实际显示帧率、丢帧率、发送队列深度、网络往返时间和码率。分别记录采集、编码、网络、解码和显示所花时间的中位数与 P95/P99；跨设备单向时间需校时或使用可比的端到端测量方法，不能直接相减未同步的时钟。

在同一局域网、不同网络直连和 Relay 三种条件下分别记录数据。输入到画面的延迟应通过可重复的端到端测试测量，不能直接用网络 RTT 代替。只有跑完对应设备和网络场景的测试，才能报告 1080p / 60 fps 及延迟结果。
