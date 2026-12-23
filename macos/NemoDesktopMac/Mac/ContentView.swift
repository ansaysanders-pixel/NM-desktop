import AppKit
import SwiftUI

/// Liquid Glass main interface, matching the Windows / Android / iOS look.
struct ContentView: View {
    @ObservedObject var model = NetworkModel.shared
    @State private var target = ""
    @State private var code = ""
    @State private var useLongCode = false
    @State private var showCode = false
    @State private var showLongCodeEditor = false
    @State private var longCodeInput = ""
    @State private var tab = 0
    @State private var notice = ""

    var body: some View {
        ZStack {
            Theme.canvas.ignoresSafeArea()
            // Soft light orbs behind the frosted glass cards.
            Circle().fill(Color.blue.opacity(0.09)).frame(width: 360, height: 360)
                .blur(radius: 70).offset(x: -260, y: -220).allowsHitTesting(false)
            Circle().fill(Color.mint.opacity(0.20)).frame(width: 320, height: 320)
                .blur(radius: 70).offset(x: 280, y: 230).allowsHitTesting(false)

            if model.viewerActive, let opened = model.openedView {
                viewerStage(opened: opened)
            } else {
                VStack(spacing: 18) {
                    header
                    HStack(spacing: 16) {
                        hostCard
                        clientCard
                    }
                    if !notice.isEmpty {
                        Text(notice).font(.footnote).foregroundStyle(Theme.muted)
                    }
                    Spacer(minLength: 0)
                }
                .padding(28)
                .frame(maxWidth: 1040, maxHeight: .infinity)
            }
        }
        .frame(minWidth: 900, minHeight: 640)
        .onAppear {
            Task { await model.loadDisplays() }
        }
        .sheet(isPresented: $showLongCodeEditor) { longCodeSheet }
    }

    private var header: some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text("NM Desktop").font(.system(size: 26, weight: .bold)).foregroundStyle(Theme.ink)
                Text("端到端加密远程控制与文件传输").font(.subheadline).foregroundStyle(Theme.muted)
            }
            Spacer()
            HStack(spacing: 8) {
                Text(model.ticket != nil ? "● 本机可连接" : model.hostBusy ? "◌ 正在准备" : "○ 本机未开放")
                    .font(.footnote).foregroundStyle(model.ticket != nil ? Theme.emerald : Theme.muted)
                Divider().frame(height: 16)
                Picker("", selection: $tab) {
                    Text("连接").tag(0)
                    Text("设置").tag(1)
                }.pickerStyle(.segmented).frame(width: 150)
            }
        }
    }

    private var hostCard: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Text("本机连接授权").font(.system(size: 18, weight: .bold)).foregroundStyle(Theme.ink)
                Spacer()
                Toggle("允许对方操作本机", isOn: Binding(
                    get: { model.prefs.allowControl },
                    set: { model.setAllowControl($0) }
                ))
                .toggleStyle(.switch)
                .tint(Theme.accent)
            }
            Text("通过连接凭据与验证码开放远程访问，支持 Windows、Android 与 iOS 端。")
                .font(.footnote).foregroundStyle(Theme.muted)

            if tab == 0 {
                HStack(spacing: 12) {
                    glassField(title: "本机设备 ID", value: formattedDeviceId, action: { copy(formattedDeviceId) })
                    glassField(title: "临时验证码", value: showCode ? model.prefs.accessCode : "••••••••••",
                               action: { copy(model.prefs.accessCode) },
                               trailing: {
                                   AnyView(HStack(spacing: 6) {
                                       Button(showCode ? "隐藏" : "显示") { showCode.toggle() }
                                       Button("刷新") { model.regenerateCode() }
                                   })
                               })
                }
                HStack(spacing: 10) {
                    Button(model.hostRunning ? "停止本机连接" : "允许连接本机") {
                        if model.hostRunning { model.stopHost() } else { model.startHost() }
                    }
                    .buttonStyle(GlassButtonStyle(danger: model.hostRunning))
                    Text(model.hostStatus)
                        .font(.footnote).foregroundStyle(model.hostError ? Theme.danger : Theme.emerald)
                        .lineLimit(2)
                }
                HStack(spacing: 12) {
                    Text(model.longCodeEnabled ? "长期验证码 已启用" : "长期验证码 未启用")
                        .font(.footnote).foregroundStyle(Theme.muted)
                    Button("修改") { longCodeInput = ""; showLongCodeEditor = true }.font(.footnote)
                    if model.longCodeEnabled {
                        Button("关闭") { try? model.setLongCode(nil) }.font(.footnote)
                    }
                    Spacer()
                    Button("查看票据") { if let t = model.ticket { copy(t) } }
                        .font(.footnote).disabled(model.ticket == nil)
                }
                if !model.screenPermission {
                    permissionRow(text: "需要「屏幕录制」权限才能共享画面。", button: "前往授权") {
                        CaptureEngine.requestScreenRecordingAccess()
                    }
                }
                if model.prefs.allowControl && !model.inputPermission {
                    permissionRow(text: "已保持远程控制授权；开启「输入监控」后可接收远端键鼠。", button: "授权输入监控") {
                        CaptureEngine.requestInputMonitoringAccess()
                    }
                }
            } else {
                settingsList
            }
        }
        .padding(20)
        .glassCard()
    }

    private var clientCard: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("连接远端伙伴").font(.system(size: 18, weight: .bold)).foregroundStyle(Theme.ink)
            Text("粘贴对方连接凭据，或输入曾连接过的 10 位设备 ID。")
                .font(.footnote).foregroundStyle(Theme.muted)
            VStack(alignment: .leading, spacing: 8) {
                Text("连接凭据 / 设备 ID").font(.caption).foregroundStyle(Theme.muted)
                TextField("nmrelay://… 或 147 788 9459", text: $target)
                    .textFieldStyle(.roundedBorder)
                HStack {
                    Text("验证码").font(.caption).foregroundStyle(Theme.muted)
                    TextField("对方提供的验证码", text: $code).textFieldStyle(.roundedBorder)
                    Toggle("使用长期验证码", isOn: $useLongCode).font(.caption).toggleStyle(.checkbox)
                }
            }
            HStack(spacing: 8) {
                Button("连接 / 发起远控") { connect(watch: false) }
                    .buttonStyle(GlassButtonStyle())
                Button("观看模式") { connect(watch: true) }
                    .buttonStyle(GlassButtonStyle())
                Button("测试延迟") { model.ping(ticket: effectiveTarget, code: effectiveCode, useLongCode: useLongCode) }
                    .font(.caption).disabled(model.clientBusy)
            }
            Button("发送文件…") { pickFile() }
                .font(.caption).disabled(model.clientBusy)
            Text(model.clientStatus)
                .font(.footnote).foregroundStyle(model.clientError ? Theme.danger : Theme.muted)
                .lineLimit(3)

            Divider().background(Theme.outline)
            HStack(spacing: 8) {
                Text("最近连接").font(.system(size: 14, weight: .semibold)).foregroundStyle(Theme.ink)
                let onlineCount = model.recent.filter { model.online[$0.peer] == true }.count
                if onlineCount > 0 {
                    Text("● \(onlineCount) 台在线")
                        .font(.caption2.weight(.bold))
                        .foregroundStyle(.white)
                        .padding(.horizontal, 8).padding(.vertical, 3)
                        .background(Theme.emerald, in: Capsule())
                }
            }
            if model.recent.isEmpty {
                Text("暂无连接记录").font(.footnote).foregroundStyle(Theme.subtle)
            } else {
                List(model.recent.prefix(8)) { entry in
                    let isOnline = model.online[entry.peer] == true
                    let known = model.online[entry.peer] != nil
                    HStack {
                        VStack(alignment: .leading) {
                            Text(entry.name ?? (entry.number.map { RecentEntry.formattedDeviceId($0) } ?? "远端设备"))
                                .font(.caption).foregroundStyle(Theme.ink)
                            Text(entry.formattedTime).font(.caption2).foregroundStyle(Theme.subtle)
                        }
                        Text(isOnline ? "● 在线" : (known ? "○ 离线" : "○ 检测中"))
                            .font(.caption2.weight(.bold))
                            .foregroundStyle(isOnline ? .white : Theme.muted)
                            .padding(.horizontal, 8).padding(.vertical, 3)
                            .background(isOnline ? Theme.emerald : Theme.mint,
                                        in: Capsule())
                        Spacer()
                        if let ticket = entry.ticket {
                            Button("重连") {
                                target = ticket
                                code = model.prefs.accessCode
                                model.openView(ticket: ticket, code: code, useLongCode: entry.hasRememberedCode)
                            }.font(.caption)
                        }
                    }
                }
                .listStyle(.plain)
                .frame(maxHeight: 150)
            }
        }
        .padding(20)
        .glassCard()
    }

    private var settingsList: some View {
        VStack(alignment: .leading, spacing: 12) {
            Picker("画质档位", selection: $model.prefs.quality) {
                ForEach(["auto", "original", "ultra", "high", "balanced", "smooth", "low"], id: \.self) { quality in
                    Text(quality).tag(quality)
                }
            }
            Picker("外观", selection: $model.prefs.theme) {
                Text("浅色").tag("light"); Text("深色").tag("dark"); Text("跟随系统").tag("system")
            }
            Picker("采集显示器", selection: $model.prefs.displayIndex) {
                ForEach(model.displays.indices, id: \.self) { index in
                    Text(model.displays[index].name).tag(index)
                }
            }
            Toggle("远控时同步剪贴板", isOn: $model.prefs.clipboardSync)
            Toggle("接入前需本机手动确认", isOn: $model.prefs.manualConfirm)
            Toggle("信任已配对主控免确认", isOn: $model.prefs.trustPaired)
            Toggle("远端音频", isOn: $model.prefs.audioEnabled)
            HStack {
                Text("接收目录：" + model.prefs.receiveDir).font(.caption).foregroundStyle(Theme.muted)
                Spacer()
                Button("选择…") { pickDirectory() }.font(.caption)
            }
        }
    }

    private var longCodeSheet: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("设置长期验证码").font(.headline)
            Text("8–32 位英文字母或数字；本机仅保存 Argon2id 派生凭据。")
                .font(.footnote).foregroundStyle(Theme.muted)
            SecureField("长期验证码", text: $longCodeInput).textFieldStyle(.roundedBorder)
            HStack {
                Button("取消") { showLongCodeEditor = false }
                Spacer()
                Button("保存") {
                    do {
                        try model.setLongCode(longCodeInput)
                        showLongCodeEditor = false
                    } catch {
                        notice = String(describing: error)
                    }
                }.buttonStyle(GlassButtonStyle())
            }
        }
        .padding(24).frame(width: 380)
    }

    private func viewerStage(opened: OpenedView) -> some View {
        ZStack(alignment: .top) {
            MacVideoStage(engine: model.viewerEngine)
                .background(Color.black)
            HStack {
                Text(opened.allowsInput ? "正在远程控制" : "正在观看")
                    .font(.caption).foregroundStyle(.white)
                    .padding(.horizontal, 12).padding(.vertical, 6)
                    .background(.ultraThinMaterial, in: Capsule())
                Spacer()
                Button("断开") { model.closeView() }
                    .buttonStyle(GlassButtonStyle(danger: true))
            }
            .padding(14)
        }
    }

    private var formattedDeviceId: String {
        let raw = DeviceNumber.read() ?? "0000000000"
        return raw.count == 10 ? "\(raw.prefix(3)) \(raw.dropFirst(3).prefix(3)) \(raw.dropFirst(6))" : raw
    }

    private var effectiveTarget: String {
        if let match = try?NSRegularExpression(pattern: #"\d{3}\s?\d{3}\s?\d{4}"#)
            .firstMatch(in: target, options: [], range: NSRange(target.startIndex..., in: target)),
           let range = Range(match.range, in: target) {
            let digits = String(target[range]).filter(\.isNumber)
            if let entry = RecentConnectionsStore.shared.findByNumber(digits).entry, let ticket = entry.ticket {
                return ticket
            }
        }
        return target.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private var effectiveCode: String {
        code.isEmpty ? model.prefs.accessCode : code
    }

    private func connect(watch: Bool) {
        _ = watch
        model.openView(ticket: effectiveTarget, code: effectiveCode, useLongCode: useLongCode)
    }

    private func copy(_ value: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(value, forType: .string)
        notice = "已复制到剪贴板"
    }

    private func pickDirectory() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        if panel.runModal() == .OK, let url = panel.url {
            model.prefs.receiveDir = url.path
            _ = NativeCore.setReceiveDir(url.path)
        }
    }

    private func pickFile() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.allowsMultipleSelection = false
        if panel.runModal() == .OK, let url = panel.url {
            model.sendFile(url: url, ticket: effectiveTarget, code: effectiveCode, useLongCode: useLongCode)
        }
    }

    private func glassField(title: String, value: String, action: @escaping () -> Void,
                            trailing: (() -> AnyView)? = nil) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(title).font(.caption).foregroundStyle(Theme.muted)
                Spacer()
                Button("复制") { action() }.font(.caption2)
            }
            HStack {
                Text(value).font(.system(size: 15, weight: .semibold)).foregroundStyle(Theme.ink)
                Spacer()
                if let trailing { trailing() }
            }
        }
        .padding(10)
        .background(.white.opacity(0.66), in: RoundedRectangle(cornerRadius: 12))
        .overlay(RoundedRectangle(cornerRadius: 12).stroke(Theme.outline, lineWidth: 1))
    }

    private func permissionRow(text: String, button: String, action: @escaping () -> Void) -> some View {
        HStack {
            Text(text).font(.caption2).foregroundStyle(Theme.ochre)
            Spacer()
            Button(button, action: action).font(.caption2)
        }
    }
}

private extension View {
    func glassCard() -> some View {
        background(.white.opacity(0.58), in: RoundedRectangle(cornerRadius: 20))
            .overlay(RoundedRectangle(cornerRadius: 20).stroke(Theme.edge, lineWidth: 1))
            .shadow(color: .black.opacity(0.05), radius: 18, y: 6)
    }
}

private struct GlassButtonStyle: ButtonStyle {
    var danger = false
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 13, weight: .semibold))
            .foregroundStyle(.white)
            .padding(.horizontal, 14).padding(.vertical, 8)
            .background(danger ? Theme.danger : Theme.accent, in: Capsule())
            .opacity(configuration.isPressed ? 0.8 : 1)
    }
}

/// AppKit bridge that owns the display layer and translates mouse/keyboard events.
struct MacVideoStage: NSViewRepresentable {
    let engine: ViewerEngine?

    func makeCoordinator() -> Coordinator { Coordinator(engine: engine) }

    func makeNSView(context: Context) -> VideoStageView {
        let view = VideoStageView()
        view.engine = engine
        context.coordinator.monitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .keyUp, .flagsChanged]) { event in
            context.coordinator.handleKey(event)
            return event
        }
        return view
    }

    func updateNSView(_ nsView: VideoStageView, context: Context) {
        nsView.engine = engine
    }

    static func dismantleNSView(_ nsView: VideoStageView, coordinator: Coordinator) {
        if let monitor = coordinator.monitor { NSEvent.removeMonitor(monitor) }
    }

    final class Coordinator {
        let engine: ViewerEngine?
        var monitor: Any?
        init(engine: ViewerEngine?) { self.engine = engine }

        func handleKey(_ event: NSEvent) {
            let down: Bool
            switch event.type {
            case .keyDown: down = true
            case .keyUp: down = false
            case .flagsChanged: down = true
            default: return
            }
            engine?.key(virtualKey: UInt16(event.keyCode), down: down,
                        modifiers: CGEventFlags(rawValue: UInt64(event.modifierFlags.rawValue)), chars: down ? event.characters : nil)
        }
    }
}

final class VideoStageView: NSView {
    weak var engine: ViewerEngine?
    private let display = VideoDisplayView(frame: .zero)

    override init(frame: CGRect) {
        super.init(frame: frame)
        wantsLayer = true
        display.autoresizingMask = [.width, .height]
        addSubview(display)
    }

    required init?(coder: NSCoder) { fatalError("VideoStageView is created in code") }

    override func layout() {
        super.layout()
        display.frame = bounds
    }

    override var acceptsFirstResponder: Bool { true }

    private func local(_ event: NSEvent) -> CGPoint {
        let p = convert(event.locationInWindow, from: nil)
        return CGPoint(x: p.x, y: bounds.height - p.y)
    }

    override func mouseMoved(with event: NSEvent) { engine?.mouse(at: local(event), action: 0) }
    override func mouseDown(with event: NSEvent) { engine?.mouse(at: local(event), action: 1) }
    override func mouseUp(with event: NSEvent) { engine?.mouse(at: local(event), action: 2) }
    override func rightMouseDown(with event: NSEvent) { engine?.mouse(at: local(event), action: 3) }
    override func rightMouseUp(with event: NSEvent) { engine?.mouse(at: local(event), action: 4) }
    override func otherMouseDown(with event: NSEvent) { engine?.mouse(at: local(event), action: 5) }
    override func otherMouseUp(with event: NSEvent) { engine?.mouse(at: local(event), action: 6) }
    override func mouseDragged(with event: NSEvent) { engine?.mouse(at: local(event), action: 0) }
    override func scrollWheel(with event: NSEvent) {
        let delta = event.deltaY != 0 ? Int(event.deltaY * 3) : Int(event.deltaX * 3)
        engine?.wheel(at: local(event), delta: delta)
    }
}
