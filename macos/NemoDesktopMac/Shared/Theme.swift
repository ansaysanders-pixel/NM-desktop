import CoreText
import SwiftUI

extension Font {
    /// The bundled art typeface (雅痞-简, PostScript name `YuppySC-Regular`).
    static func art(_ size: CGFloat, weight: Font.Weight = .regular) -> Font {
        let base = CTFontCreateWithName("YuppySC-Regular" as CFString, size, nil)
        let wantsBold: Bool
        switch weight {
        case .medium, .semibold, .bold, .heavy, .black: wantsBold = true
        default: wantsBold = false
        }
        guard wantsBold else { return Font(base) }
        if let emboldened = CTFontCreateCopyWithSymbolicTraits(base, size, nil, .traitBold, .traitBold) {
            return Font(emboldened)
        }
        return Font(base)
    }
}

/// The palette and the frosted white glass pieces every screen is built from, matching
/// the Android app's look: translucent white surfaces over a pale blue canvas with
/// soft light orbs, ink text and a blue accent.
enum Theme {
    static let ink = Color(red: 20 / 255, green: 28 / 255, blue: 43 / 255)
    static let muted = Color(red: 75 / 255, green: 89 / 255, blue: 110 / 255)
    static let subtle = Color(red: 120 / 255, green: 134 / 255, blue: 155 / 255)
    static let accent = Color(red: 10 / 255, green: 122 / 255, blue: 1)
    static let emerald = Color(red: 15 / 255, green: 138 / 255, blue: 95 / 255)
    static let danger = Color(red: 201 / 255, green: 53 / 255, blue: 69 / 255)
    static let outline = Color(red: 203 / 255, green: 213 / 255, blue: 225 / 255)
    static let edge = Color(red: 200 / 255, green: 212 / 255, blue: 228 / 255)
    static let wellBorder = Color(red: 188 / 255, green: 201 / 255, blue: 219 / 255)
    static let switchOff = Color(red: 148 / 255, green: 163 / 255, blue: 184 / 255).opacity(0.33)

    /// Tile icon backgrounds.
    static let mint = Color(red: 224 / 255, green: 245 / 255, blue: 236 / 255)
    static let sky = Color(red: 225 / 255, green: 239 / 255, blue: 1)
    static let lilac = Color(red: 236 / 255, green: 233 / 255, blue: 1)
    static let violet = Color(red: 86 / 255, green: 67 / 255, blue: 178 / 255)
    static let amber = Color(red: 255 / 255, green: 242 / 255, blue: 222 / 255)
    static let ochre = Color(red: 165 / 255, green: 98 / 255, blue: 16 / 255)

    static let canvas = Color(red: 244 / 255, green: 247 / 255, blue: 251 / 255)
}

extension View {
    /// Text in the bundled art typeface.
    func art(_ size: CGFloat, weight: Font.Weight = .regular, color: Color = Theme.ink) -> some View {
        font(.art(size, weight: weight)).foregroundColor(color)
    }
}

/// Scales a control down slightly while it is pressed.
struct PressableStyle: ButtonStyle {
    var pressedScale: CGFloat = 0.97

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .scaleEffect(configuration.isPressed ? pressedScale : 1)
            .opacity(configuration.isPressed ? 0.88 : 1)
            .animation(.easeOut(duration: 0.12), value: configuration.isPressed)
    }
}

/// The pale canvas with three soft orbs of light behind everything.
struct CanvasBackground: View {
    var body: some View {
        GeometryReader { proxy in
            let width = proxy.size.width
            let height = proxy.size.height
            let least = min(width, height)
            ZStack {
                LinearGradient(
                    colors: [Color(red: 249 / 255, green: 251 / 255, blue: 1),
                             Color(red: 238 / 255, green: 243 / 255, blue: 250 / 255),
                             Color(red: 245 / 255, green: 248 / 255, blue: 252 / 255)],
                    startPoint: .topLeading, endPoint: .bottomTrailing)
                orb(Color(red: 180 / 255, green: 216 / 255, blue: 1).opacity(0.40), radius: least * 0.65,
                    center: CGPoint(x: width * 0.12, y: height * 0.08))
                orb(Color(red: 184 / 255, green: 240 / 255, blue: 224 / 255).opacity(0.36), radius: least * 0.60,
                    center: CGPoint(x: width * 0.90, y: height * 0.30))
                orb(Color(red: 214 / 255, green: 222 / 255, blue: 1).opacity(0.32), radius: least * 0.68,
                    center: CGPoint(x: width * 0.45, y: height * 0.88))
            }
        }
        .ignoresSafeArea()
    }

    private func orb(_ color: Color, radius: CGFloat, center: CGPoint) -> some View {
        Circle()
            .fill(RadialGradient(colors: [color, .clear], center: .center, startRadius: 0, endRadius: radius))
            .frame(width: radius * 2, height: radius * 2)
            .position(center)
    }
}

/// A frosted white card.
struct GlassCard<Content: View>: View {
    var padding: CGFloat = 20
    var spacing: CGFloat = 13
    @ViewBuilder var content: () -> Content

    var body: some View {
        VStack(alignment: .leading, spacing: spacing) { content() }
            .padding(padding)
            .frame(maxWidth: .infinity)
            .background(RoundedRectangle(cornerRadius: 26, style: .continuous).fill(Color.white.opacity(0.74)))
            .overlay(
                RoundedRectangle(cornerRadius: 26, style: .continuous)
                    .strokeBorder(
                        LinearGradient(colors: [Color.white.opacity(0.96), Theme.edge.opacity(0.52)],
                                       startPoint: .topLeading, endPoint: .bottomTrailing),
                        lineWidth: 1)
            )
            .shadow(color: Color(red: 22 / 255, green: 44 / 255, blue: 82 / 255).opacity(0.10), radius: 16, y: 6)
    }
}

/// A recessed area inside a card.
struct GlassWell<Content: View>: View {
    var tinted = false
    var spacing: CGFloat = 0
    @ViewBuilder var content: () -> Content

    var body: some View {
        VStack(alignment: .leading, spacing: spacing) { content() }
            .padding(.horizontal, 14)
            .padding(.vertical, 11)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                RoundedRectangle(cornerRadius: 18, style: .continuous)
                    .fill(tinted ? Theme.sky.opacity(0.65) : Color.white.opacity(0.58))
            )
            .overlay(
                RoundedRectangle(cornerRadius: 18, style: .continuous)
                    .strokeBorder(tinted ? Color.white.opacity(0.92) : Theme.wellBorder.opacity(0.45), lineWidth: 1)
            )
    }
}

/// A small secondary button.
struct GlassPill: View {
    let text: String
    var enabled = true
    var textColor = Theme.ink
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            Text(text)
                .lineLimit(1)
                .art(12.5, weight: .semibold, color: enabled ? textColor : Theme.subtle)
                .padding(.horizontal, 13)
                .padding(.vertical, 6)
                .background(
                    Capsule()
                        .fill(Color.white.opacity(enabled ? 0.88 : 0.45))
                        .overlay(Capsule().strokeBorder(Color.white.opacity(0.95), lineWidth: 1))
                        .shadow(color: .black.opacity(enabled ? 0.07 : 0), radius: 2, y: 1)
                )
        }
        .buttonStyle(PressableStyle())
        .disabled(!enabled)
    }
}

/// A secondary button that stretches to the width of its row.
struct GlassWidePill: View {
    let text: String
    var height: CGFloat = 44
    var enabled = true
    var expands = true
    var textColor = Theme.ink
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            Text(text)
                .lineLimit(1)
                .minimumScaleFactor(0.7)
                .art(13, weight: .semibold, color: enabled ? textColor : Theme.subtle)
                .padding(.horizontal, 12)
                .frame(maxWidth: expands ? .infinity : nil)
                .frame(height: height)
                .background(
                    Capsule()
                        .fill(Color.white.opacity(enabled ? 0.88 : 0.45))
                        .overlay(Capsule().strokeBorder(Color.white.opacity(0.95), lineWidth: 1))
                        .shadow(color: .black.opacity(enabled ? 0.07 : 0), radius: 3, y: 1)
                )
        }
        .buttonStyle(PressableStyle())
        .disabled(!enabled)
    }
}

/// The primary filled button.
struct GlassCtaButton: View {
    let text: String
    var enabled = true
    var danger = false
    var height: CGFloat = 44
    /// False keeps the button to the width of its label.
    var expands = true
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            Text(text)
                .lineLimit(1)
                .minimumScaleFactor(0.7)
                .art(14, weight: .bold, color: .white.opacity(enabled ? 1 : 0.85))
                .padding(.horizontal, 20)
                .frame(maxWidth: expands ? .infinity : nil)
                .frame(height: height)
                .background(Capsule().fill(danger ? Theme.danger : Theme.accent).opacity(enabled ? 1 : 0.42))
        }
        .buttonStyle(PressableStyle())
        .disabled(!enabled)
    }
}

/// A single-line text field.
struct GlassInputBox: View {
    @Binding var value: String
    let placeholder: String
    var masked = false
    /// Puts the keyboard up as soon as the field appears.
    var autofocus = false
    var onDone: (() -> Void)?

    @FocusState private var focused: Bool
    private let shape = RoundedRectangle(cornerRadius: 18, style: .continuous)

    var body: some View {
        ZStack(alignment: .leading) {
            shape
                .fill(Color.white.opacity(0.72))
                .overlay(shape.strokeBorder(Theme.wellBorder.opacity(0.6), lineWidth: 1))
            field
                .focused($focused)
                .art(15, weight: .semibold)
                #if os(iOS)
                .textInputAutocapitalization(.never)
                .keyboardType(.asciiCapable)
                .submitLabel(onDone == nil ? .done : .go)
                #endif
                .autocorrectionDisabled(true)
                .onSubmit { onDone?() }
                .padding(.horizontal, 15)
        }
        .frame(height: 46)
        .onAppear { if autofocus { focused = true } }
    }

    @ViewBuilder private var field: some View {
        if masked {
            ZStack(alignment: .leading) {
                SecureField("", text: $value)
                if value.isEmpty {
                    Text(placeholder).art(13.5, color: Theme.subtle).lineLimit(1).allowsHitTesting(false)
                }
            }
        } else {
            TextField(placeholder, text: $value)
        }
    }
}

/// A wide two-line action with an icon tile, as on the partner card.
struct GlassActionTile: View {
    let title: String
    let subtitle: String
    let symbol: String
    let iconBackground: Color
    let iconColor: Color
    var enabled = true
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) {
                Image(systemName: symbol)
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundColor(iconColor)
                    .frame(width: 36, height: 36)
                    .background(
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .fill(iconBackground)
                            .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .strokeBorder(Color.white.opacity(0.85), lineWidth: 1))
                    )
                VStack(alignment: .leading, spacing: 1) {
                    Text(title).lineLimit(1).art(13.5, weight: .bold, color: enabled ? Theme.ink : Theme.subtle)
                    Text(subtitle).lineLimit(1).art(11.5, color: Theme.muted)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 11)
            .background(
                RoundedRectangle(cornerRadius: 18, style: .continuous)
                    .fill(Color.white.opacity(enabled ? 0.84 : 0.45))
                    .overlay(RoundedRectangle(cornerRadius: 18, style: .continuous)
                        .strokeBorder(Color.white.opacity(0.94), lineWidth: 1))
                    .shadow(color: .black.opacity(enabled ? 0.06 : 0), radius: 3, y: 1)
            )
        }
        .buttonStyle(PressableStyle())
        .disabled(!enabled)
    }
}

/// The three-tab selector under the masthead.
struct GlassSegmentedBar: View {
    let options: [String]
    @Binding var selection: Int

    var body: some View {
        HStack(spacing: 4) {
            ForEach(options.indices, id: \.self) { index in
                let selected = index == selection
                Button { selection = index } label: {
                    Text(options[index])
                        .lineLimit(1)
                        .minimumScaleFactor(0.6)
                        .art(14, weight: selected ? .bold : .medium, color: selected ? Theme.ink : Theme.muted)
                        .padding(.horizontal, 6)
                        .frame(maxWidth: .infinity)
                        .frame(height: 38)
                        .background(
                            Capsule()
                                .fill(Color.white.opacity(selected ? 0.95 : 0))
                                .overlay(Capsule().strokeBorder(Color.white.opacity(selected ? 1 : 0), lineWidth: 1))
                                .shadow(color: Color(red: 22 / 255, green: 44 / 255, blue: 82 / 255).opacity(selected ? 0.10 : 0), radius: 3, y: 1)
                        )
                }
                .buttonStyle(.plain)
            }
        }
        .padding(4)
        .background(
            Capsule()
                .fill(Color.white.opacity(0.70))
                .overlay(Capsule().strokeBorder(Color.white.opacity(0.92), lineWidth: 1))
                .shadow(color: Color(red: 22 / 255, green: 44 / 255, blue: 82 / 255).opacity(0.08), radius: 8, y: 3)
        )
    }
}

/// A switch in the app's colors: white thumb on a blue or grey track.
struct GlassSwitch: View {
    @Binding var isOn: Bool
    var enabled = true

    var body: some View {
        Button {
            withAnimation(.easeInOut(duration: 0.18)) { isOn.toggle() }
        } label: {
            Capsule()
                .fill(isOn ? Theme.accent : Theme.switchOff)
                .frame(width: 51, height: 31)
                .overlay(
                    Circle()
                        .fill(Color.white)
                        .shadow(color: .black.opacity(0.18), radius: 2, y: 1)
                        .padding(2)
                        .frame(maxWidth: .infinity, alignment: isOn ? .trailing : .leading)
                )
        }
        .buttonStyle(PressableStyle(pressedScale: 1))
        .disabled(!enabled)
        .opacity(enabled ? 1 : 0.55)
    }
}

/// A caption and the controls that belong to it: on one row when they fit, stacked
/// when the language makes the row too wide.
struct LabelControls<Controls: View>: View {
    let label: String
    var spacing: CGFloat = 6
    @ViewBuilder var controls: () -> Controls

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: spacing) {
                caption
                Spacer(minLength: 8)
                controls()
            }
            VStack(alignment: .leading, spacing: 6) {
                caption
                HStack(spacing: spacing) { controls() }
            }
        }
    }

    private var caption: some View {
        Text(label).lineLimit(1).art(12.5, weight: .bold, color: Theme.muted)
    }
}

/// A centered dialog over a dimmed screen, with the title row every dialog shares.
struct GlassModal<Content: View>: View {
    let title: String
    var dismiss: () -> Void
    @ViewBuilder var content: () -> Content

    var body: some View {
        ZStack {
            Color.black.opacity(0.30).ignoresSafeArea()

            VStack(alignment: .leading, spacing: 12) {
                HStack(alignment: .center) {
                    Text(title)
                        .lineLimit(2)
                        .minimumScaleFactor(0.7)
                        .art(19, weight: .bold)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    Button(action: dismiss) {
                        Text("×")
                            .font(.system(size: 16, weight: .bold))
                            .foregroundColor(Theme.muted)
                            .frame(width: 30, height: 30)
                            .background(
                                Circle()
                                    .fill(Color.white)
                                    .overlay(Circle().strokeBorder(Color(red: 214 / 255, green: 224 / 255, blue: 238 / 255), lineWidth: 1))
                            )
                    }
                    .buttonStyle(PressableStyle())
                }
                content()
            }
            .padding(22)
            .background(
                RoundedRectangle(cornerRadius: 26, style: .continuous)
                    .fill(Color(red: 248 / 255, green: 251 / 255, blue: 1).opacity(0.97))
                    .overlay(RoundedRectangle(cornerRadius: 26, style: .continuous).strokeBorder(Color.white, lineWidth: 1))
                    .shadow(color: .black.opacity(0.18), radius: 20, y: 8)
            )
            .padding(.horizontal, 24)
        }
        .transition(.opacity)
    }
}
