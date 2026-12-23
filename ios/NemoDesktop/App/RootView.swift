import SwiftUI
import UniformTypeIdentifiers

/// The three tabs, the dialogs above them and the viewer window.
struct RootView: View {
    @Environment(\.strings) private var s
    @ObservedObject private var net = NetworkController.shared
    @ObservedObject private var host = HostSession.shared
    @ObservedObject private var recent = RecentConnectionsStore.shared
    @ObservedObject private var files = FileTransferStore.shared
    @ObservedObject private var presenter = ViewerPresenter.shared

    /// The dialog on top of everything, in priority order.
    private enum Dialog: Equatable {
        case auth, broadcast, editLong, clearLong, ticket, guide, settings
        case history(RecentEntry)
    }

    @State private var selectedTab = 0
    @State private var partnerInput = ""
    @State private var revealLocalCode = false
    @State private var showTicket = false
    @State private var showGuide = false
    @State private var showSettings = false
    @State private var showEditLong = false
    @State private var showClearLong = false
    @State private var historyMenu: RecentEntry?
    @State private var localNotice: LocalNotice?
    @State private var deviceNumber: String? = DeviceNumber.read()
    @State private var pickSendFile = false
    @State private var pickFolder = false
    @State private var shareText: String?
    @State private var pendingSendTarget = ""
    @State private var pendingSendEntry: RecentEntry?

    // MARK: - Derived state

    private var ticket: String { net.status.ticket }
    /// The screen is captured and the endpoint serves it.
    private var hostOnline: Bool { host.active && !ticket.isEmpty }
    /// The endpoint is open for partners, with or without the broadcast running.
    private var sharing: Bool { host.armed }
    private var busy: Bool { net.status.busy || net.status.viewerOpen }

    private var statusMessage: String {
        if let localNotice { return localNotice.text(s) }
        return net.status.hostMessage.text(s)
    }

    private var statusError: Bool {
        (localNotice?.isError ?? false) || net.status.hostMessage.isError
    }

    private var mastheadStatus: String {
        if hostOnline { return s.mastheadHostOnline }
        if sharing || net.status.busy { return s.mastheadHostPreparing }
        return s.mastheadHostOffline
    }

    private var dialog: Dialog? {
        if net.authPrompt != nil { return .auth }
        if sharing && !host.active { return .broadcast }
        if showEditLong { return .editLong }
        if showClearLong { return .clearLong }
        if showTicket { return .ticket }
        if showGuide { return .guide }
        if showSettings { return .settings }
        if let entry = historyMenu { return .history(entry) }
        return nil
    }

    private var codeBinding: Binding<String> {
        Binding(get: { net.verificationCode }, set: { net.changeCode($0) })
    }

    private var shareBinding: Binding<Bool> {
        Binding(get: { shareText != nil }, set: { if !$0 { shareText = nil } })
    }

    private var viewerBinding: Binding<ViewerPresenter.Session?> {
        Binding(get: { presenter.session }, set: { if $0 == nil { presenter.dismiss() } })
    }

    // MARK: - Layout

    var body: some View {
        ZStack {
            CanvasBackground()

            ScrollView {
                VStack(spacing: 16) {
                    masthead
                    GlassSegmentedBar(options: [s.tabsPartners, s.tabsLocal, s.tabsRecent], selection: $selectedTab)
                    tabContent
                    footer
                }
                .padding(.horizontal, 18)
                .padding(.vertical, 14)
                .frame(maxWidth: 640)
                .frame(maxWidth: .infinity)
            }
            .scrollDismissesKeyboard(.interactively)

            if let dialog {
                dialogView(dialog)
                    .transition(.opacity)
                    .zIndex(1)
            }
        }
        .animation(.easeInOut(duration: 0.2), value: dialog)
        .preferredColorScheme(.light)
        .sheet(isPresented: $pickSendFile) {
            SendFilePicker { url in handlePickedFile(url) }
        }
        .sheet(isPresented: $pickFolder) {
            FolderPicker { url in
                if files.enableCustomFolder(url) { localNotice = .customFolderEnabled }
            }
        }
        .sheet(isPresented: shareBinding) {
            ShareSheet(text: shareText ?? "")
        }
        .fullScreenCover(item: viewerBinding) { session in
            ViewerScreen(session: session) {
                presenter.dismiss()
                presenter.closed()
            }
        }
    }

    private var masthead: some View {
        HStack(spacing: 10) {
            Image("nmdesk_icon")
                .resizable()
                .scaledToFit()
                .frame(width: 40, height: 40)
                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(Color.white.opacity(0.85), lineWidth: 1))
                .shadow(color: Theme.accent.opacity(0.30), radius: 6, y: 3)
            VStack(alignment: .leading, spacing: 1) {
                Text("Nemo desktop").lineLimit(1).minimumScaleFactor(0.7).art(21, weight: .bold)
                Text(NetworkController.localDeviceName).lineLimit(1).truncationMode(.tail).art(12, color: Theme.muted)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            HStack(spacing: 8) {
                GlassPill(text: mastheadStatus, textColor: hostOnline ? Theme.emerald : Theme.muted) { selectedTab = 1 }
                GlassPill(text: s.commonSettings, action: openSettings)
            }
        }
    }

    private var footer: some View {
        HStack {
            Text(hostOnline ? s.footerHostOpenView : s.footerHostClosed).art(12, color: Theme.muted)
            Spacer()
            Text(s.footerEdition).art(12, color: Theme.subtle)
        }
        .padding(.top, 4)
        .padding(.bottom, 8)
    }

    @ViewBuilder private var tabContent: some View {
        switch selectedTab {
        case 1:
            localTab
        case 2:
            recentCard
            SecurityStatusCard(
                receiveEnabled: files.config.enabled,
                hasLongCode: net.longConfigured,
                clientMessage: net.status.clientMessage,
                onCopyTicket: {
                    if ticket.isEmpty {
                        showTicket = true
                    } else {
                        copy(ticket, notice: .copiedTicketShort)
                        selectedTab = 1
                    }
                },
                onOpenSettings: openSettings)
        default:
            PartnerControlCard(
                input: $partnerInput,
                busy: busy,
                clientMessage: net.status.clientMessage,
                onPaste: pasteTicket,
                onShowGuide: { showGuide = true },
                onConnect: { net.initiateOutgoing(rawTarget: partnerInput, mode: .remote) },
                onWatch: { net.initiateOutgoing(rawTarget: partnerInput, mode: .watch) },
                onSendFile: { sendFile(target: partnerInput, entry: nil) },
                onOpenSettings: openSettings,
                onPing: { net.initiateOutgoing(rawTarget: partnerInput, mode: .ping) })
            recentCard
        }
    }

    private var recentCard: some View {
        RecentConnectionsCard(entries: recent.entries, busy: busy, onQuickReconnect: reconnect) { historyMenu = $0 }
    }

    private var localTab: some View {
        LocalHostCard(
            deviceName: NetworkController.localDeviceName,
            formattedId: NetworkController.formatDeviceId(deviceNumber),
            hasDeviceId: deviceNumber != nil,
            code: codeBinding,
            revealCode: $revealLocalCode,
            hasLongCode: net.longConfigured,
            sharing: sharing,
            capturing: host.active,
            busy: net.status.busy,
            ticket: ticket,
            statusMessage: statusMessage,
            statusError: statusError,
            onToggleReveal: {
                localNotice = nil
                withAnimation(.easeInOut(duration: 0.18)) { revealLocalCode.toggle() }
            },
            onRefreshCode: { net.changeCode(nil) },
            onCopyId: {
                if let deviceNumber { copy(deviceNumber, notice: .copiedDeviceId) }
            },
            onCopyCode: { copy(net.verificationCode, notice: .copiedTempCode) },
            onEditLong: { showEditLong = true },
            onClearLong: { showClearLong = true },
            onViewTicket: { showTicket = true },
            onShareTicket: { shareTicket(ticket) },
            onCopyTicket: { copyTicket() },
            onStartHost: {
                localNotice = nil
                net.startHost()
            },
            onStopHost: {
                localNotice = nil
                net.stopHost()
            })
    }

    // MARK: - Dialogs

    @ViewBuilder
    private func dialogView(_ dialog: Dialog) -> some View {
        switch dialog {
        case .auth:
            if let prompt = net.authPrompt {
                PartnerAuthDialog(
                    prompt: prompt,
                    dismiss: { net.dismissAuthPrompt() },
                    confirm: { code, useLong in net.submitAuthPrompt(code: code, useLong: useLong) })
                    .id(prompt.id)
            }
        case .broadcast:
            BroadcastDialog {
                localNotice = nil
                net.stopHost()
            }
        case .editLong:
            EditLongCodeDialog(dismiss: { showEditLong = false }) { code in
                net.manageLong(code)
                showEditLong = false
            }
        case .clearLong:
            ClearLongCodeDialog(dismiss: { showClearLong = false }) {
                net.manageLong(nil)
                showClearLong = false
            }
        case .ticket:
            TicketDialog(
                ticket: ticket,
                onCopy: {
                    copy(ticket, notice: .copiedTicketShort)
                    showTicket = false
                },
                onShare: {
                    shareTicket(ticket)
                    showTicket = false
                },
                goLocal: {
                    showTicket = false
                    selectedTab = 1
                },
                dismiss: { showTicket = false })
        case .guide:
            GuideDialog(dismiss: { showGuide = false })
        case .settings:
            SettingsDialog(
                onNotice: { localNotice = $0 },
                chooseFolder: { pickFolder = true },
                dismiss: { showSettings = false })
        case let .history(entry):
            HistoryMenuDialog(
                entry: entry,
                onRemote: {
                    historyMenu = nil
                    connect(entry, mode: .remote)
                },
                onWatch: {
                    historyMenu = nil
                    connect(entry, mode: .watch)
                },
                onSendFile: {
                    historyMenu = nil
                    sendFile(target: entry.ticket ?? "", entry: entry)
                },
                onForgetCode: {
                    RecentConnectionsStore.shared.forgetCode(peer: entry.peer)
                    historyMenu = nil
                },
                dismiss: { historyMenu = nil })
        }
    }

    // MARK: - Actions

    private func openSettings() {
        localNotice = nil
        showSettings = true
    }

    /// The entry's number formatted for display, or its ticket when none was reported.
    private func displayTarget(_ entry: RecentEntry) -> String {
        entry.number.map(NetworkController.formatDeviceId) ?? (entry.ticket ?? "")
    }

    /// Connects to a recent partner, filling the input with what identified it.
    private func connect(_ entry: RecentEntry, mode: NetworkController.OutgoingMode) {
        partnerInput = displayTarget(entry)
        net.initiateOutgoing(rawTarget: partnerInput, mode: mode, selection: entry)
    }

    /// Tapping a recent partner resumes it in the mode it was last used.
    private func reconnect(_ entry: RecentEntry) {
        connect(entry, mode: entry.watch ? .watch : .remote)
    }

    private func pasteTicket() {
        guard let clip = UIPasteboard.general.string?.trimmingCharacters(in: .whitespacesAndNewlines), !clip.isEmpty else { return }
        partnerInput = String(clip.prefix(8192))
    }

    /// Copies `value` for this device only; the clipboard entry expires within the hour.
    private func copy(_ value: String, notice: LocalNotice) {
        guard !value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        UIPasteboard.general.setItems([[UTType.utf8PlainText.identifier: value]], options: [
            .localOnly: true,
            .expirationDate: Date().addingTimeInterval(60 * 60),
        ])
        withAnimation { localNotice = notice }
    }

    private func copyTicket() {
        if ticket.isEmpty {
            withAnimation { localNotice = .ticketMissing }
        } else {
            copy(ticket, notice: .copiedTicket)
        }
    }

    private func shareTicket(_ ticket: String) {
        if ticket.isEmpty {
            withAnimation { localNotice = .ticketMissing }
        } else {
            shareText = ticket
        }
    }

    /// An empty target asks the user for the partner first, as on Android.
    private func sendFile(target: String, entry: RecentEntry?) {
        let clean = target.trimmingCharacters(in: .whitespacesAndNewlines)
        if clean.isEmpty {
            localNotice = nil
            net.initiateOutgoing(rawTarget: "", mode: .send)
            return
        }
        pendingSendTarget = clean
        pendingSendEntry = entry
        pickSendFile = true
    }

    private func handlePickedFile(_ url: URL) {
        let accessed = url.startAccessingSecurityScopedResource()
        defer { if accessed { url.stopAccessingSecurityScopedResource() } }
        do {
            let file = try FileTransferStore.shared.prepareSendFile(url: url)
            net.initiateOutgoing(rawTarget: pendingSendTarget, mode: .send, selection: pendingSendEntry,
                                 sendFile: PendingSendFile(file))
        } catch FileTransferError.tooLarge {
            net.reportClientFailure(.fileTooLarge)
        } catch FileTransferError.nameTooLong {
            net.reportClientFailure(.fileNameLong)
        } catch {
            net.reportClientFailure(.fileUnreadable)
        }
        pendingSendEntry = nil
    }
}
