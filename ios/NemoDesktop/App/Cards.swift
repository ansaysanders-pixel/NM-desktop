import SwiftUI

/// "Remote partner device": where a connection to a partner starts.
struct PartnerControlCard: View {
    @Environment(\.strings) private var s
    @Binding var input: String
    let busy: Bool
    let clientMessage: ClientMessage
    var onPaste: () -> Void
    var onShowGuide: () -> Void
    var onConnect: () -> Void
    var onWatch: () -> Void
    var onSendFile: () -> Void
    var onOpenSettings: () -> Void
    var onPing: () -> Void

    var body: some View {
        GlassCard {
            // Like Android: the heading takes the rest of the row and wraps; the pills keep their size.
            HStack(alignment: .top, spacing: 8) {
                heading
                    .frame(maxWidth: .infinity, alignment: .leading)
                buttons
            }

            HStack(spacing: 8) {
                GlassInputBox(value: $input, placeholder: s.partnerPlaceholder, onDone: onConnect)
                GlassCtaButton(text: s.commonConnect, enabled: !busy, expands: false, action: onConnect)
            }

            HStack(spacing: 10) {
                GlassActionTile(title: s.tileFileTransfer, subtitle: s.tileFileTransferSub, symbol: "arrow.up.doc",
                                iconBackground: Theme.mint, iconColor: Theme.emerald, enabled: !busy, action: onSendFile)
                GlassActionTile(title: s.tileWatch, subtitle: s.tileWatchSub, symbol: "eye",
                                iconBackground: Theme.sky, iconColor: Theme.accent, enabled: !busy, action: onWatch)
            }
            HStack(spacing: 10) {
                GlassActionTile(title: s.tileSettings, subtitle: s.tileSettingsSub, symbol: "gearshape",
                                iconBackground: Theme.lilac, iconColor: Theme.violet, action: onOpenSettings)
                GlassActionTile(title: s.tilePing, subtitle: s.tilePingSub, symbol: "speedometer",
                                iconBackground: Theme.amber, iconColor: Theme.ochre, enabled: !busy, action: onPing)
            }

            GlassWell {
                Text(clientMessage.text(s))
                    .fixedSize(horizontal: false, vertical: true)
                    .art(13, weight: .medium, color: clientMessage.isError ? Theme.danger : Theme.muted)
            }
        }
    }

    private var heading: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(s.partnerTitle).art(19, weight: .bold)
            Text(s.partnerSubtitle).art(12, color: Theme.muted)
        }
    }

    private var buttons: some View {
        HStack(spacing: 6) {
            GlassPill(text: s.commonPaste, action: onPaste)
            GlassPill(text: s.partnerHowTo, action: onShowGuide)
        }
    }
}

/// "This device's access": what partners need to connect here, and the switch that opens it.
struct LocalHostCard: View {
    @Environment(\.strings) private var s
    let deviceName: String
    let formattedId: String
    let hasDeviceId: Bool
    @Binding var code: String
    @Binding var revealCode: Bool
    let hasLongCode: Bool
    /// The endpoint is open and the broadcast prompt is up.
    let sharing: Bool
    /// The screen is being captured and encoded.
    let capturing: Bool
    let busy: Bool
    let ticket: String
    let statusMessage: String
    let statusError: Bool
    var onToggleReveal: () -> Void
    var onRefreshCode: () -> Void
    var onCopyId: () -> Void
    var onCopyCode: () -> Void
    var onEditLong: () -> Void
    var onClearLong: () -> Void
    var onViewTicket: () -> Void
    var onShareTicket: () -> Void
    var onCopyTicket: () -> Void
    var onStartHost: () -> Void
    var onStopHost: () -> Void

    /// Codes may only be edited while this device is closed.
    private var editable: Bool { !sharing && !busy }

    var body: some View {
        GlassCard {
            VStack(alignment: .leading, spacing: 3) {
                Text(s.hostTitle).art(19, weight: .bold)
                Text(s.hostSubtitle(name: deviceName)).art(12, color: Theme.muted)
            }

            GlassWell {
                LabelControls(label: s.hostDeviceIdLabel) {
                    GlassPill(text: s.commonCopy, enabled: hasDeviceId, action: onCopyId)
                }
                Text(formattedId).art(22, weight: .bold).padding(.top, 4)
            }

            GlassWell(spacing: 6) {
                LabelControls(label: s.hostTempCodeLabel) {
                    GlassPill(text: revealCode ? s.commonHide : s.commonShow, action: onToggleReveal)
                    GlassPill(text: s.commonRefresh, enabled: editable, action: onRefreshCode)
                    GlassPill(text: s.commonCopy, enabled: NetworkController.validCode(code), action: onCopyCode)
                }
                if revealCode && !sharing {
                    GlassInputBox(value: $code, placeholder: s.hostTempCodePlaceholder)
                } else {
                    Text(revealCode ? code : String(repeating: "•", count: max(code.count, 8)))
                        .lineLimit(1)
                        .minimumScaleFactor(0.5)
                        .art(21, weight: .bold, color: revealCode ? Theme.accent : Theme.muted)
                }
            }

            GlassWell(tinted: true) {
                HStack(spacing: 8) {
                    longCodeState
                        .frame(maxWidth: .infinity, alignment: .leading)
                    longCodePills
                }
            }

            HStack(alignment: .top, spacing: 12) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(s.hostAllowControl).art(14, weight: .bold)
                    Text(s.hostAllowControlHintIos)
                        .fixedSize(horizontal: false, vertical: true)
                        .art(12, color: Theme.muted)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                GlassSwitch(isOn: .constant(false), enabled: false)
            }
            .padding(.vertical, 2)

            if sharing {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 8) { stopControls }
                    VStack(spacing: 8) { stopControls }
                }
            } else {
                GlassCtaButton(text: s.hostStart, enabled: !busy, action: onStartHost)
            }

            Text(statusMessage)
                .fixedSize(horizontal: false, vertical: true)
                .art(12.5, weight: .medium, color: statusError ? Theme.danger : capturing ? Theme.emerald : Theme.muted)
        }
    }

    private var longCodeState: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(s.hostLongCodeLabel).art(13.5, weight: .bold)
            Text(hasLongCode ? s.hostLongCodeStateOn : s.hostLongCodeStateOff)
                .lineLimit(3)
                .minimumScaleFactor(0.8)
                .art(12, color: hasLongCode ? Theme.emerald : Theme.muted)
        }
    }

    private var longCodePills: some View {
        HStack(spacing: 6) {
            GlassPill(text: hasLongCode ? s.hostModify : s.hostSetUp, enabled: editable, action: onEditLong)
            if hasLongCode {
                GlassPill(text: s.hostTurnOff, enabled: editable, action: onClearLong)
            }
            GlassPill(text: s.hostTicket, enabled: !ticket.isEmpty, action: onViewTicket)
        }
    }

    @ViewBuilder private var stopControls: some View {
        GlassCtaButton(text: s.hostStop, enabled: !busy, danger: true, action: onStopHost)
        if !ticket.isEmpty {
            GlassCtaButton(text: s.hostCopyTicket, action: onCopyTicket)
            GlassWidePill(text: s.commonShare, expands: false, action: onShareTicket)
        }
    }
}

/// The partners this device connected to, newest first.
struct RecentConnectionsCard: View {
    @Environment(\.strings) private var s
    let entries: [RecentEntry]
    let busy: Bool
    var onQuickReconnect: (RecentEntry) -> Void
    var onOpenMenu: (RecentEntry) -> Void

    var body: some View {
        GlassCard {
            VStack(alignment: .leading, spacing: 3) {
                Text(s.recentTitle).art(19, weight: .bold)
                Text(s.recentSubtitle).art(12, color: Theme.muted)
            }

            if entries.isEmpty {
                GlassWell {
                    VStack(spacing: 6) {
                        Image(systemName: "laptopcomputer")
                            .font(.system(size: 16, weight: .semibold))
                            .foregroundColor(Theme.accent)
                            .frame(width: 44, height: 44)
                            .background(
                                RoundedRectangle(cornerRadius: 14, style: .continuous)
                                    .fill(Color(red: 227 / 255, green: 240 / 255, blue: 1))
                                    .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous)
                                        .strokeBorder(Color.white, lineWidth: 1))
                            )
                        Text(s.recentEmptyTitle).art(14, weight: .bold)
                        Text(s.recentEmptyBody)
                            .multilineTextAlignment(.center)
                            .art(12, color: Theme.muted)
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 16)
                }
            } else {
                VStack(spacing: 8) {
                    ForEach(entries) { entry in
                        GlassWell {
                            HStack(spacing: 8) {
                                summary(entry)
                                entryButtons(entry)
                            }
                        }
                    }
                }
            }
        }
    }

    private func summary(_ entry: RecentEntry) -> some View {
        Button { onQuickReconnect(entry) } label: {
            let mode = entry.watch ? s.recentModeWatch : s.recentModeRemote
            let remembered = entry.hasRememberedCode ? s.recentRemembered : ""
            VStack(alignment: .leading, spacing: 2) {
                Text(entry.displayName(s)).lineLimit(1).truncationMode(.tail).art(14.5, weight: .bold)
                Text("\(entry.formattedNumber(s)) · \(entry.formattedTime) · \(mode)\(remembered)")
                    .lineLimit(1)
                    .art(12, color: Theme.muted)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(busy)
    }

    private func entryButtons(_ entry: RecentEntry) -> some View {
        HStack(spacing: 6) {
            GlassPill(text: s.recentReconnect, enabled: !busy) { onQuickReconnect(entry) }
            GlassPill(text: "···") { onOpenMenu(entry) }
        }
    }
}

/// "Connection & security status" on the third tab.
struct SecurityStatusCard: View {
    @Environment(\.strings) private var s
    let receiveEnabled: Bool
    let hasLongCode: Bool
    let clientMessage: ClientMessage
    var onCopyTicket: () -> Void
    var onOpenSettings: () -> Void

    var body: some View {
        GlassCard {
            VStack(alignment: .leading, spacing: 3) {
                Text(s.securityTitle).art(19, weight: .bold)
                Text(s.securitySubtitle).art(12, color: Theme.muted)
            }

            HStack(spacing: 10) {
                GlassWell(spacing: 3) {
                    Text(s.securitySessionLabel).art(12, color: Theme.muted)
                    Text(s.securitySessionValue).art(13.5, weight: .bold, color: Theme.emerald)
                }
                GlassWell(spacing: 3) {
                    Text(s.securityFileLabel).art(12, color: Theme.muted)
                    Text(receiveEnabled ? s.securityFileOn : s.securityFileOff)
                        .lineLimit(2)
                        .art(13.5, weight: .bold, color: receiveEnabled ? Theme.emerald : Theme.muted)
                }
            }
            HStack(spacing: 10) {
                GlassWell(spacing: 3) {
                    Text(s.securityAuthLabel).art(12, color: Theme.muted)
                    Text(hasLongCode ? s.securityAuthBoth : s.securityAuthTemp).art(13.5, weight: .bold, color: Theme.accent)
                }
                GlassWell(spacing: 3) {
                    Text(s.securityArchLabel).art(12, color: Theme.muted)
                    Text(s.securityArchValue).art(13.5, weight: .bold, color: Theme.accent)
                }
            }

            GlassWell {
                Text(clientMessage.text(s))
                    .fixedSize(horizontal: false, vertical: true)
                    .art(13, weight: .medium, color: clientMessage.isError ? Theme.danger : Theme.ink)
            }

            HStack(spacing: 10) {
                GlassWidePill(text: s.securityLocalTicket, height: 40, action: onCopyTicket)
                GlassWidePill(text: s.securitySettings, height: 40, action: onOpenSettings)
            }
        }
    }
}
