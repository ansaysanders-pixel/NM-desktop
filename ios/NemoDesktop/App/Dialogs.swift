import SwiftUI

/// Asks for the partner's code before a first connection.
struct PartnerAuthDialog: View {
    @Environment(\.strings) private var s
    let prompt: PendingAuthPrompt
    var dismiss: () -> Void
    var confirm: (String, Bool) -> Void
    @State private var code = ""
    @State private var useLong = false

    var body: some View {
        GlassModal(title: s.authTitle, dismiss: dismiss) {
            Text(prompt.errorHint?.text(s) ?? s.authHint)
                .fixedSize(horizontal: false, vertical: true)
                .art(14, color: prompt.errorHint == nil ? Theme.muted : Theme.danger)
            GlassInputBox(value: $code, placeholder: useLong ? s.authPlaceholderLong : s.authPlaceholderTemp,
                          masked: true, autofocus: true, onDone: { confirm(code, useLong) })
                .onChange(of: code) { value in
                    if value.count > 32 { code = String(value.prefix(32)) }
                }
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 1) {
                    Text(s.authUseLong).art(13.5, weight: .bold)
                    if prompt.remembersLongCode {
                        Text(s.authRememberHint).art(11.5, color: Theme.subtle)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                GlassSwitch(isOn: $useLong)
            }
            HStack(spacing: 10) {
                GlassCtaButton(text: s.authContinue) { confirm(code, useLong) }
                GlassWidePill(text: s.commonCancel, action: dismiss)
            }
        }
    }
}

/// Sets a new long code; the user types it twice.
struct EditLongCodeDialog: View {
    private enum Problem { case malformed, mismatch }

    @Environment(\.strings) private var s
    var dismiss: () -> Void
    var save: (String) -> Void
    @State private var first = ""
    @State private var second = ""
    @State private var problem: Problem?

    var body: some View {
        GlassModal(title: s.longEditTitle, dismiss: dismiss) {
            Text(problem == nil ? s.longEditHint : (problem == .mismatch ? s.noticeLongMismatch : s.noticeLongCodeInvalid))
                .fixedSize(horizontal: false, vertical: true)
                .art(14, color: problem == nil ? Theme.muted : Theme.danger)

            VStack(alignment: .leading, spacing: 5) {
                Text(s.longNewLabel).art(12.5, weight: .bold)
                GlassInputBox(value: $first, placeholder: s.longNewPlaceholder, masked: true, autofocus: true)
                    .onChange(of: first) { value in
                        first = String(value.prefix(32))
                        problem = nil
                    }
            }
            VStack(alignment: .leading, spacing: 5) {
                Text(s.longConfirmLabel).art(12.5, weight: .bold)
                GlassInputBox(value: $second, placeholder: s.longConfirmPlaceholder, masked: true,
                              onDone: { submit() })
                    .onChange(of: second) { value in
                        second = String(value.prefix(32))
                        problem = nil
                    }
            }

            HStack(spacing: 10) {
                GlassCtaButton(text: s.longSave) { submit() }
                GlassWidePill(text: s.commonCancel, action: dismiss)
            }
        }
    }

    private func submit() {
        if !NetworkController.validLongCode(first) {
            problem = .malformed
        } else if first != second {
            problem = .mismatch
        } else {
            save(first)
        }
    }
}

/// Confirms turning the long code off.
struct ClearLongCodeDialog: View {
    @Environment(\.strings) private var s
    var dismiss: () -> Void
    var confirm: () -> Void

    var body: some View {
        GlassModal(title: s.longClearTitle, dismiss: dismiss) {
            Text(s.longClearBody)
                .fixedSize(horizontal: false, vertical: true)
                .art(14, color: Theme.muted)
            HStack(spacing: 10) {
                GlassCtaButton(text: s.longClearConfirm, danger: true) { confirm() }
                GlassWidePill(text: s.commonCancel, action: dismiss)
            }
        }
    }
}

/// Shows this device's ticket, or where to create one.
struct TicketDialog: View {
    @Environment(\.strings) private var s
    let ticket: String
    var onCopy: () -> Void
    var onShare: () -> Void
    var goLocal: () -> Void
    var dismiss: () -> Void

    var body: some View {
        GlassModal(title: s.ticketTitle, dismiss: dismiss) {
            if ticket.isEmpty {
                Text(s.ticketEmpty)
                    .fixedSize(horizontal: false, vertical: true)
                    .art(14, color: Theme.muted)
                GlassCtaButton(text: s.ticketGoLocal, action: goLocal)
            } else {
                Text(s.ticketBody)
                    .fixedSize(horizontal: false, vertical: true)
                    .art(14, color: Theme.muted)
                ScrollView {
                    Text(ticket)
                        .lineSpacing(5)
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(12)
                }
                .frame(minHeight: 76, maxHeight: 140)
                .background(
                    RoundedRectangle(cornerRadius: 16, style: .continuous)
                        .fill(Color.white.opacity(0.85))
                        .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(Theme.outline, lineWidth: 1))
                )
                HStack(spacing: 8) {
                    GlassCtaButton(text: s.ticketCopy, action: onCopy)
                    GlassWidePill(text: s.commonShare, height: 44, expands: false, action: onShare)
                    GlassWidePill(text: s.commonClose, height: 44, expands: false, action: dismiss)
                }
            }
        }
    }
}

/// Explains how to connect to a partner.
struct GuideDialog: View {
    @Environment(\.strings) private var s
    var dismiss: () -> Void

    var body: some View {
        GlassModal(title: s.guideTitle, dismiss: dismiss) {
            ScrollView {
                Text(s.guideBody)
                    .fixedSize(horizontal: false, vertical: true)
                    .lineSpacing(4)
                    .art(14, color: Theme.muted)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(maxHeight: 320)
            GlassCtaButton(text: s.guideOk) { dismiss() }
        }
    }
}

/// Actions for one recent partner.
struct HistoryMenuDialog: View {
    @Environment(\.strings) private var s
    let entry: RecentEntry
    var onRemote: () -> Void
    var onWatch: () -> Void
    var onSendFile: () -> Void
    var onForgetCode: () -> Void
    var dismiss: () -> Void

    var body: some View {
        GlassModal(title: entry.displayName(s), dismiss: dismiss) {
            Text("\(entry.formattedNumber(s)) · \(entry.formattedTime)").art(12, color: Theme.muted)
            VStack(spacing: 8) {
                GlassCtaButton(text: s.menuRemote) { onRemote() }
                GlassWidePill(text: s.menuWatch, height: 40) { onWatch() }
                GlassWidePill(text: s.menuSendFile, height: 40) { onSendFile() }
                if entry.hasRememberedCode {
                    GlassWidePill(text: s.menuForgetCode, height: 40, textColor: Theme.danger) { onForgetCode() }
                }
            }
        }
    }
}

/// Receive settings, app language and the platform note.
struct SettingsDialog: View {
    @Environment(\.strings) private var s
    @EnvironmentObject private var language: LanguageStore
    @ObservedObject private var files = FileTransferStore.shared
    var onNotice: (LocalNotice) -> Void
    var chooseFolder: () -> Void
    var dismiss: () -> Void

    var body: some View {
        GlassModal(title: s.settingsTitle, dismiss: dismiss) {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    Text(s.settingsReceiveHint)
                        .fixedSize(horizontal: false, vertical: true)
                        .art(14, color: Theme.muted)

                    Text(files.config.label(s))
                        .fixedSize(horizontal: false, vertical: true)
                        .art(13, weight: .bold, color: files.config.enabled ? Theme.emerald : Theme.ink)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 11)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(
                            RoundedRectangle(cornerRadius: 15, style: .continuous)
                                .fill(Color.white.opacity(0.82))
                                .overlay(RoundedRectangle(cornerRadius: 15, style: .continuous).strokeBorder(Theme.outline, lineWidth: 1))
                        )

                    HStack(spacing: 8) {
                        GlassCtaButton(text: s.settingsSaveToDownloads) {
                            files.enableSystemDownloads()
                            NetworkController.shared.applyReceiveSetting()
                            onNotice(.receiveEnabled)
                        }
                        GlassWidePill(text: s.settingsChooseFolder, height: 42) { chooseFolder() }
                    }
                    if files.config.enabled {
                        GlassWidePill(text: s.settingsDisableReceive, height: 40, textColor: Theme.danger) {
                            files.disableReceive()
                            NetworkController.shared.applyReceiveSetting()
                        }
                    }

                    Divider().overlay(Theme.ink.opacity(0.09))

                    HStack(spacing: 8) {
                        Text(s.settingsLanguage).art(13.5, weight: .bold)
                        Spacer(minLength: 8)
                        Menu {
                            ForEach(AppLanguage.allCases) { option in
                                Button {
                                    language.select(option)
                                } label: {
                                    if option == language.language {
                                        Label(option == .system ? s.settingsLanguageSystem : option.autonym, systemImage: "checkmark")
                                    } else {
                                        Text(option == .system ? s.settingsLanguageSystem : option.autonym)
                                    }
                                }
                            }
                        } label: {
                            HStack(spacing: 4) {
                                Text(language.language == .system ? s.settingsLanguageSystem : language.language.autonym)
                                    .lineLimit(1)
                                Image(systemName: "chevron.up.chevron.down").font(.system(size: 11, weight: .semibold))
                            }
                            .art(13, weight: .semibold, color: Theme.accent)
                            .padding(.horizontal, 11)
                            .padding(.vertical, 7)
                            .background(
                                Capsule()
                                    .fill(Theme.sky.opacity(0.9))
                                    .overlay(Capsule().strokeBorder(Color.white, lineWidth: 1))
                            )
                        }

                    }
                    Text(s.settingsIosNote)
                        .fixedSize(horizontal: false, vertical: true)
                        .art(11.5, color: Theme.subtle)
                }
            }
            .frame(maxHeight: 420)
            GlassWidePill(text: s.settingsDone, height: 40) { dismiss() }
        }
    }
}

/// Waits for the user to start the screen broadcast in the system dialog.
struct BroadcastDialog: View {
    @Environment(\.strings) private var s
    @ObservedObject private var host = HostSession.shared
    var cancel: () -> Void

    var body: some View {
        GlassModal(title: s.broadcastTitle, dismiss: cancel) {
            Text(s.broadcastBody)
                .fixedSize(horizontal: false, vertical: true)
                .art(14, color: Theme.muted)
            VStack(spacing: 10) {
                BroadcastPicker()
                    .frame(width: 64, height: 64)
                Text(s.broadcastWaiting)
                    .multilineTextAlignment(.center)
                    .art(12, color: host.active ? Theme.emerald : Theme.muted)
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, 6)
            GlassWidePill(text: s.broadcastCancel) { cancel() }
        }
    }
}
