import UIKit

/// The remote screen, edge to edge, with the glass HUD over it: a status bar on top,
/// a dock of controls at the bottom, a compact PC keyboard and a text bar for the
/// remote IME. Port of Android's `ViewerActivity`.
final class ViewerViewController: UIViewController, UITextFieldDelegate {
    private let onClose: () -> Void
    private let s = L10n.current

    private let videoWidth: Int
    private let videoHeight: Int
    private let allowControl: Bool
    private let titlePrefix: String

    // Picture and gesture layer
    private var videoView: VideoDisplayView?
    private let videoLock = NSLock()
    private let overlay = RemoteOverlayView()

    // Top HUD
    private let topScroll = UIScrollView()
    private let topBar = UIStackView()
    private let statusLabel = UILabel()
    private var scaleButton: UIButton?
    private var zoomResetButton: UIButton?
    private let expandPill = UIButton(type: .system)

    // Bottom dock
    private let bottomScroll = UIScrollView()
    private let bottomDock = UIStackView()
    private var mouseDockButton: UIButton?
    private var keyboardDockButton: UIButton?
    private var textDockButton: UIButton?

    // Compact keyboard
    private let keyboardPanel = UIView()
    private let keyboardBoard = UIView()
    private var keyboardRows: [[(button: UIButton, weight: CGFloat)]] = []

    // Inline text bar
    private let textBar = UIView()
    private let textBarStack = UIStackView()
    private let textInput = UITextField()

    private let toastLabel = ToastLabel()

    // Interactive state
    private var fillRemote = false
    private var hudCollapsed = false
    private var keyboardVisible = false
    private var textBarVisible = false
    private var keyboardShift = false
    private var keyboardCtrl = false
    private var keyboardAlt = false
    private var keyboardSymbols = false
    private var keyboardInset: CGFloat = 0

    // Decoder
    private let running = Flag()
    private var worker: Thread?
    private var sessionClosed = false

    private var video: VideoDisplayView? { videoLock.locked { videoView } }

    // MARK: - Colors

    private let ink = UIColor(red: 20 / 255, green: 28 / 255, blue: 43 / 255, alpha: 1)
    private let muted = UIColor(red: 75 / 255, green: 89 / 255, blue: 110 / 255, alpha: 1)
    private let subtle = UIColor(red: 112 / 255, green: 126 / 255, blue: 148 / 255, alpha: 1)
    private let accent = UIColor(red: 10 / 255, green: 122 / 255, blue: 1, alpha: 1)
    private let emerald = UIColor(red: 15 / 255, green: 138 / 255, blue: 95 / 255, alpha: 1)
    private let danger = UIColor(red: 201 / 255, green: 53 / 255, blue: 69 / 255, alpha: 1)
    private var shadowColor: CGColor { UIColor(red: 22 / 255, green: 44 / 255, blue: 82 / 255, alpha: 1).cgColor }

    private func white(_ alpha: CGFloat) -> UIColor { UIColor(white: 1, alpha: alpha / 255) }

    private func rgba(_ red: CGFloat, _ green: CGFloat, _ blue: CGFloat, _ alpha: CGFloat) -> UIColor {
        UIColor(red: red / 255, green: green / 255, blue: blue / 255, alpha: alpha / 255)
    }

    private func artFont(_ size: CGFloat) -> UIFont {
        UIFont(name: "YuppySC-Regular", size: size) ?? .systemFont(ofSize: size, weight: .semibold)
    }

    private static func roundedUp(_ size: CGSize) -> CGSize {
        CGSize(width: size.width.rounded(.up), height: size.height.rounded(.up))
    }

    // MARK: - Lifecycle

    init(session: ViewerPresenter.Session, onClose: @escaping () -> Void) {
        self.onClose = onClose
        videoWidth = session.width
        videoHeight = session.height
        allowControl = session.allowControl
        titlePrefix = session.remoteName.isEmpty ? "" : "\(session.remoteName) · "
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError("ViewerViewController is created in code") }

    override var prefersStatusBarHidden: Bool { true }
    override var prefersHomeIndicatorAutoHidden: Bool { true }

    deinit {
        NotificationCenter.default.removeObserver(self)
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = UIColor(red: 12 / 255, green: 16 / 255, blue: 24 / 255, alpha: 1)

        overlay.videoWidth = videoWidth
        overlay.videoHeight = videoHeight
        overlay.allowControl = allowControl
        overlay.floatingMouseVisible = allowControl
        overlay.labels = (s.mouseLeft, s.mouseRight, s.mouseMove)
        overlay.onTransform = { [weak self] rect in
            guard let self else { return }
            self.videoLock.locked { self.videoView }?.frame = rect
            self.updateZoomResetPill()
        }
        overlay.onHideMouse = { [weak self] in self?.mouseHidden() }
        view.addSubview(overlay)
        replaceVideo()

        buildTopHud()
        if allowControl {
            buildBottomDock()
            buildKeyboard()
            buildTextBar()
        }

        toastLabel.font = artFont(12.5)
        toastLabel.textColor = ink
        toastLabel.textAlignment = .center
        toastLabel.numberOfLines = 0
        glass(toastLabel, white: 236, radius: 16)
        toastLabel.alpha = 0
        view.addSubview(toastLabel)

        let center = NotificationCenter.default
        center.addObserver(self, selector: #selector(keyboardChanged(_:)), name: UIResponder.keyboardWillChangeFrameNotification, object: nil)
        center.addObserver(self, selector: #selector(keyboardChanged(_:)), name: UIResponder.keyboardWillHideNotification, object: nil)

        // A landscape screen opens in landscape, as Android's sensor landscape does.
        if videoWidth > videoHeight { OrientationGate.lock(to: .landscape) }
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        UIApplication.shared.isIdleTimerDisabled = true
        startDecoder()
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        UIApplication.shared.isIdleTimerDisabled = false
        OrientationGate.lock(to: .all)
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        let safe = view.safeAreaInsets
        overlay.frame = view.bounds
        overlay.safeTop = safe.top
        layoutHud(safe)
        layoutKeyboard()
        layoutTextBar(safe)
        layoutToast()
    }

    // MARK: - Glass

    private enum ChipStyle { case normal, active, danger }

    /// Translucent white surface with a bright rim and a soft shadow.
    private func glass(_ view: UIView, white alpha: CGFloat, radius: CGFloat, border: UIColor? = nil) {
        view.backgroundColor = self.white(alpha)
        view.layer.cornerRadius = radius
        view.layer.cornerCurve = .continuous
        view.layer.borderWidth = 1
        view.layer.borderColor = (border ?? self.white(245)).cgColor
        view.layer.shadowColor = shadowColor
        view.layer.shadowOpacity = 0.12
        view.layer.shadowOffset = CGSize(width: 0, height: 3)
        view.layer.shadowRadius = 6
    }

    private func makeChip(_ title: String, style: ChipStyle = .normal,
                          inset: UIEdgeInsets = UIEdgeInsets(top: 5, left: 10, bottom: 5, right: 10),
                          action: @escaping () -> Void) -> UIButton {
        let button = UIButton(type: .system)
        button.setTitle(title, for: .normal)
        button.titleLabel?.font = artFont(12.5)
        button.contentEdgeInsets = inset
        button.layer.cornerRadius = 14
        button.layer.cornerCurve = .continuous
        button.layer.borderWidth = 1
        button.layer.shadowColor = shadowColor
        button.layer.shadowOpacity = 0.10
        button.layer.shadowOffset = CGSize(width: 0, height: 1.5)
        button.layer.shadowRadius = 3
        button.addAction(UIAction { _ in action() }, for: .touchUpInside)
        styleChip(button, style)
        return button
    }

    private func styleChip(_ button: UIButton, _ style: ChipStyle) {
        switch style {
        case .normal:
            button.backgroundColor = white(242)
            button.layer.borderColor = rgba(210, 220, 235, 230).cgColor
            button.setTitleColor(ink, for: .normal)
        case .active:
            button.backgroundColor = accent
            button.layer.borderColor = white(120).cgColor
            button.setTitleColor(.white, for: .normal)
        case .danger:
            button.backgroundColor = danger
            button.layer.borderColor = white(120).cgColor
            button.setTitleColor(.white, for: .normal)
        }
    }

    // MARK: - HUD

    private func buildTopHud() {
        statusLabel.font = artFont(12)
        statusLabel.textColor = ink
        statusLabel.lineBreakMode = .byTruncatingTail
        statusLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        statusLabel.setContentHuggingPriority(.defaultLow, for: .horizontal)
        statusLabel.text = s.viewerSyncing(prefix: titlePrefix)

        let scale = makeChip(s.viewerFit) { [weak self] in
            guard let self else { return }
            self.fillRemote.toggle()
            self.scaleButton?.setTitle(self.fillRemote ? self.s.viewerFill : self.s.viewerFit, for: .normal)
            self.overlay.fillRemote = self.fillRemote
            self.overlay.resetViewport()
        }
        scaleButton = scale

        let zoomReset = makeChip("1.0×") { [weak self] in self?.overlay.resetViewport() }
        zoomReset.isHidden = true
        zoomResetButton = zoomReset

        let hide = makeChip(s.commonHide) { [weak self] in self?.setHudCollapsed(true) }
        let disconnect = makeChip(s.viewerDisconnect, style: .danger) { [weak self] in self?.close() }

        topBar.axis = .horizontal
        topBar.spacing = 5
        topBar.alignment = .center
        topBar.layoutMargins = UIEdgeInsets(top: 6, left: 12, bottom: 6, right: 8)
        topBar.isLayoutMarginsRelativeArrangement = true
        let barItems: [UIView] = [statusLabel, scale, zoomReset, hide, disconnect]
        for item in barItems { topBar.addArrangedSubview(item) }
        glass(topBar, white: 222, radius: 22)

        // The scroll view only serves a bar wider than the screen; its inset keeps the shadow from being clipped.
        topScroll.showsHorizontalScrollIndicator = false
        topScroll.contentInset = UIEdgeInsets(top: 16, left: 16, bottom: 16, right: 16)
        topScroll.contentOffset = CGPoint(x: -16, y: -16)
        topScroll.addSubview(topBar)
        view.addSubview(topScroll)

        expandPill.setTitle(s.viewerTools, for: .normal)
        expandPill.titleLabel?.font = artFont(12.5)
        expandPill.contentEdgeInsets = UIEdgeInsets(top: 7, left: 14, bottom: 7, right: 14)
        expandPill.setTitleColor(ink, for: .normal)
        expandPill.addAction(UIAction { [weak self] _ in self?.setHudCollapsed(false) }, for: .touchUpInside)
        glass(expandPill, white: 226, radius: 18)
        expandPill.isHidden = true
        view.addSubview(expandPill)
    }

    private func buildBottomDock() {
        let dockInset = UIEdgeInsets(top: 7, left: 12, bottom: 7, right: 12)
        keyboardDockButton = makeChip(s.viewerKeyboard, inset: dockInset) { [weak self] in
            guard let self else { return }
            self.setKeyboardVisible(!self.keyboardVisible)
        }
        textDockButton = makeChip(s.viewerText, inset: dockInset) { [weak self] in
            guard let self else { return }
            self.setTextBarVisible(!self.textBarVisible)
        }
        mouseDockButton = makeChip(s.viewerMouse, inset: dockInset) { [weak self] in self?.toggleMouse() }
        let rotate = makeChip(s.viewerRotate, inset: dockInset) { [weak self] in self?.toggleScreenOrientation() }
        let backspace = makeChip(s.viewerBackspace, inset: dockInset) { [weak self] in self?.sendScanTap(0x0e) }
        let enter = makeChip(s.viewerEnter, inset: dockInset) { [weak self] in self?.sendScanTap(0x1c) }

        bottomDock.axis = .horizontal
        bottomDock.spacing = 6
        bottomDock.alignment = .center
        bottomDock.layoutMargins = UIEdgeInsets(top: 7, left: 10, bottom: 7, right: 10)
        bottomDock.isLayoutMarginsRelativeArrangement = true
        let items = [keyboardDockButton, textDockButton, mouseDockButton, rotate, backspace, enter]
        for item in items {
            if let item { bottomDock.addArrangedSubview(item) }
        }
        glass(bottomDock, white: 228, radius: 24)

        bottomScroll.showsHorizontalScrollIndicator = false
        bottomScroll.contentInset = UIEdgeInsets(top: 16, left: 16, bottom: 16, right: 16)
        bottomScroll.contentOffset = CGPoint(x: -16, y: -16)
        bottomDock.frame = CGRect(x: 0, y: 0, width: 10, height: 10)
        bottomScroll.addSubview(bottomDock)
        view.addSubview(bottomScroll)
    }

    private func buildTextBar() {
        textInput.font = artFont(13.5)
        textInput.textColor = ink
        textInput.attributedPlaceholder = NSAttributedString(
            string: s.viewerTextPlaceholder, attributes: [.foregroundColor: subtle, .font: artFont(13.5)])
        textInput.autocapitalizationType = .none
        textInput.autocorrectionType = .yes
        textInput.returnKeyType = .send
        textInput.enablesReturnKeyAutomatically = true
        textInput.clearButtonMode = .whileEditing
        textInput.delegate = self

        let field = UIView()
        field.heightAnchor.constraint(equalToConstant: 36).isActive = true
        glass(field, white: 252, radius: 14, border: rgba(188, 201, 219, 190))
        textInput.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            textInput.leadingAnchor.constraint(equalTo: field.leadingAnchor, constant: 12),
            textInput.trailingAnchor.constraint(equalTo: field.trailingAnchor, constant: -12),
            textInput.topAnchor.constraint(equalTo: field.topAnchor),
            textInput.bottomAnchor.constraint(equalTo: field.bottomAnchor),
        ])
        field.addSubview(textInput)

        let paste = makeChip(s.commonPaste) { [weak self] in self?.pasteClipboard() }
        let send = makeChip(s.viewerSend, style: .active) { [weak self] in self?.flushInlineText() }
        let compact = makeChip(s.viewerCompactKeyboard) { [weak self] in
            guard let self else { return }
            self.setTextBarVisible(false)
            self.setKeyboardVisible(true)
        }
        let collapse = makeChip(s.viewerCollapse) { [weak self] in self?.setTextBarVisible(false) }

        textBarStack.axis = .horizontal
        textBarStack.spacing = 5
        textBarStack.alignment = .center
        let barItems: [UIView] = [field, paste, send, compact, collapse]
        for item in barItems { textBarStack.addArrangedSubview(item) }
        field.setContentHuggingPriority(.defaultLow, for: .horizontal)
        glass(textBar, white: 242, radius: 20)
        textBar.addSubview(textBarStack)
        textBar.isHidden = true
        view.addSubview(textBar)
    }

    private func layoutHud(_ safe: UIEdgeInsets) {
        let topMargin = max(10, safe.top + 6)
        let sideMargin = max(10, max(safe.left, safe.right) + 6)
        let bottomMargin = max(10, safe.bottom + 6)
        let available = view.bounds.width - sideMargin * 2

        // Each bar sits centered, inside a scroll view that only scrolls when it is wider than the screen.
        let barSize = Self.roundedUp(topBar.systemLayoutSizeFitting(UIView.layoutFittingCompressedSize))
        let barWidth = min(available, barSize.width)
        topScroll.frame = CGRect(x: (view.bounds.width - barWidth) / 2 - 16, y: topMargin - 16,
                                 width: barWidth + 32, height: barSize.height + 32)
        topScroll.contentSize = barSize
        topBar.frame = CGRect(origin: .zero, size: barSize)

        let pillSize = Self.roundedUp(expandPill.intrinsicContentSize)
        expandPill.frame = CGRect(x: sideMargin, y: topMargin, width: pillSize.width, height: pillSize.height)

        let dockSize = Self.roundedUp(bottomDock.systemLayoutSizeFitting(UIView.layoutFittingCompressedSize))
        let dockWidth = min(available, dockSize.width)
        bottomScroll.frame = CGRect(x: (view.bounds.width - dockWidth) / 2 - 16,
                                    y: view.bounds.height - bottomMargin - dockSize.height - 16,
                                    width: dockWidth + 32, height: dockSize.height + 32)
        bottomScroll.contentSize = dockSize
        bottomDock.frame = CGRect(origin: .zero, size: dockSize)
    }

    private func layoutToast() {
        let width = min(view.bounds.width - 80, 340)
        let text = toastLabel.sizeThatFits(CGSize(width: width - 32, height: .greatestFiniteMagnitude))
        toastLabel.frame = CGRect(x: (view.bounds.width - width) / 2, y: view.bounds.height * 0.42,
                                  width: width, height: Self.roundedUp(text).height + 20)
    }

    private func updateZoomResetPill() {
        guard let zoomResetButton else { return }
        let transformed = overlay.isTransformed
        zoomResetButton.isHidden = !transformed
        if transformed {
            zoomResetButton.setTitle(s.viewerZoomReset(scale: Double(overlay.userZoom)), for: .normal)
        }
    }

    // MARK: - HUD state

    private func setHudCollapsed(_ collapsed: Bool) {
        hudCollapsed = collapsed
        topScroll.isHidden = collapsed
        if collapsed {
            setKeyboardVisible(false)
            setTextBarVisible(false)
            bottomScroll.isHidden = true
        } else {
            bottomScroll.isHidden = keyboardVisible || textBarVisible
        }
        expandPill.isHidden = !collapsed
    }

    private func setKeyboardVisible(_ visible: Bool) {
        keyboardVisible = visible
        if visible {
            if textBarVisible { setTextBarVisible(false) }
            hudCollapsed = false
            expandPill.isHidden = true
            topScroll.isHidden = false
            refreshKeyboard()
            textInput.resignFirstResponder()
        }
        keyboardPanel.isHidden = !visible
        bottomScroll.isHidden = visible || textBarVisible || hudCollapsed
        updateDockHighlight()
        view.setNeedsLayout()
    }

    private func setTextBarVisible(_ visible: Bool) {
        textBarVisible = visible
        if visible {
            if keyboardVisible { setKeyboardVisible(false) }
            hudCollapsed = false
            expandPill.isHidden = true
            topScroll.isHidden = false
        }
        textBar.isHidden = !visible
        bottomScroll.isHidden = visible || keyboardVisible || hudCollapsed
        if visible {
            textInput.becomeFirstResponder()
        } else {
            textInput.resignFirstResponder()
        }
        updateDockHighlight()
        view.setNeedsLayout()
    }

    private func updateDockHighlight() {
        if let mouseDockButton { styleChip(mouseDockButton, overlay.floatingMouseVisible ? .active : .normal) }
        if let keyboardDockButton { styleChip(keyboardDockButton, keyboardVisible ? .active : .normal) }
        if let textDockButton { styleChip(textDockButton, textBarVisible ? .active : .normal) }
    }

    private func toggleMouse() {
        overlay.floatingMouseVisible.toggle()
        updateDockHighlight()
        overlay.setNeedsDisplay()
        if !overlay.floatingMouseVisible { showToast(s.viewerMouseHidden) }
    }

    private func mouseHidden() {
        updateDockHighlight()
        showToast(s.viewerMouseHidden)
    }

    private func toggleScreenOrientation() {
        let landscape = view.bounds.width > view.bounds.height
        OrientationGate.lock(to: landscape ? .portrait : .landscape)
    }

    private func showToast(_ message: String) {
        toastLabel.text = message
        layoutToast()
        UIView.animate(withDuration: 0.2) { self.toastLabel.alpha = 1 }
        NSObject.cancelPreviousPerformTargets(withSelector: #selector(hideToast))
        perform(#selector(hideToast), with: nil, afterDelay: 2)
    }

    @objc private func hideToast() {
        UIView.animate(withDuration: 0.3) { self.toastLabel.alpha = 0 }
    }

    // MARK: - Keyboard avoidance

    @objc private func keyboardChanged(_ note: Notification) {
        guard let frameValue = note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? NSValue else { return }
        let keyboardFrame = view.convert(frameValue.cgRectValue, from: nil)
        keyboardInset = max(0, view.bounds.maxY - keyboardFrame.minY)
        let relayout = { self.view.setNeedsLayout(); self.view.layoutIfNeeded() }
        if let duration = note.userInfo?[UIResponder.keyboardAnimationDurationUserInfoKey] as? TimeInterval, duration > 0 {
            UIView.animate(withDuration: duration, delay: 0, options: [.beginFromCurrentState, Self.curve(note)], animations: relayout)
        } else {
            relayout()
        }
    }

    private static func curve(_ note: Notification) -> UIView.AnimationOptions {
        UIView.AnimationOptions(rawValue: ((note.userInfo?[UIResponder.keyboardAnimationCurveUserInfoKey] as? NSNumber)?.uintValue ?? 7) << 16)
    }

    private func layoutTextBar(_ safe: UIEdgeInsets) {
        guard allowControl else { return }
        let barHeight = Self.roundedUp(textBarStack.systemLayoutSizeFitting(UIView.layoutFittingCompressedSize)).height + 14
        let keyboard = max(keyboardInset, safe.bottom)
        let left = max(8, safe.left + 4)
        let right = max(8, safe.right + 4)
        textBar.frame = CGRect(x: left, y: view.bounds.height - keyboard - 6 - barHeight,
                               width: view.bounds.width - left - right, height: barHeight)
        textBarStack.frame = CGRect(x: 10, y: 7, width: textBar.bounds.width - 18, height: barHeight - 14)
        view.bringSubviewToFront(textBar)

        // The gesture layer keeps the cursor out of whatever covers the picture.
        let covered = textBarVisible ? keyboard + barHeight + 10 : (keyboardVisible ? keyboardPanel.frame.height + safe.bottom + 10 : 0)
        overlay.setOverlayHeight(covered)
    }

    // MARK: - Text bar

    private func pasteClipboard() {
        guard let clip = UIPasteboard.general.string, !clip.isEmpty else {
            showToast(s.viewerClipboardEmpty)
            return
        }
        NativeCore.text(clip)
        showToast(s.viewerClipboardSent)
    }

    private func flushInlineText() {
        let value = textInput.text ?? ""
        guard !value.isEmpty else { return }
        if NativeCore.text(value) { textInput.text = nil }
    }

    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
        flushInlineText()
        return true
    }

    // MARK: - Compact keyboard

    private enum KeyLook { case plain, active, primary }

    private typealias Key = (button: UIButton, weight: CGFloat)

    private func makeKey(_ title: String, weight: CGFloat, look: KeyLook, action: @escaping () -> Void) -> Key {
        let button = UIButton(type: .system)
        button.setTitle(title, for: .normal)
        button.titleLabel?.font = artFont(title.count >= 3 ? 11.5 : 13.5)
        button.titleLabel?.adjustsFontSizeToFitWidth = true
        button.titleLabel?.minimumScaleFactor = 0.6
        button.layer.cornerRadius = 10
        button.layer.cornerCurve = .continuous
        button.layer.borderWidth = 1
        button.layer.borderColor = white(210).cgColor
        button.layer.shadowColor = shadowColor
        button.layer.shadowOpacity = 0.07
        button.layer.shadowOffset = CGSize(width: 0, height: 1)
        button.layer.shadowRadius = 2
        button.setTitleColor(look == .plain ? ink : .white, for: .normal)
        button.backgroundColor = white(246)
        if look == .active { button.backgroundColor = accent }
        if look == .primary { button.backgroundColor = emerald }
        button.addAction(UIAction { _ in
            UISelectionFeedbackGenerator().selectionChanged()
            action()
        }, for: .touchUpInside)
        keyboardBoard.addSubview(button)
        return (button, weight)
    }

    private func buildKeyboard() {
        glass(keyboardPanel, white: 236, radius: 22)
        keyboardPanel.isHidden = true
        keyboardPanel.addSubview(keyboardBoard)
        view.addSubview(keyboardPanel)
        refreshKeyboard()
    }

    /// Rebuilds the keys for the current modifier and symbol state.
    private func refreshKeyboard() {
        keyboardBoard.subviews.forEach { $0.removeFromSuperview() }
        keyboardRows = []

        if keyboardSymbols {
            // Function and symbol page
            keyboardRows.append([
                makeKey("Esc", weight: 1, look: .plain) { self.dispatchSpecial(0x01, extended: false) },
                makeKey("Tab", weight: 1, look: .plain) { self.dispatchSpecial(0x0f, extended: false) },
                makeKey("Win", weight: 1, look: .plain) { self.dispatchSpecial(0x5b, extended: true) },
                makeKey("F2", weight: 1, look: .plain) { self.dispatchSpecial(0x3c, extended: false) },
                makeKey("F4", weight: 1, look: .plain) { self.dispatchSpecial(0x3e, extended: false) },
                makeKey("F5", weight: 1, look: .plain) { self.dispatchSpecial(0x3f, extended: false) },
                makeKey("F11", weight: 1, look: .plain) { self.dispatchSpecial(0x57, extended: false) },
                makeKey("Del", weight: 1, look: .plain) { self.dispatchSpecial(0x53, extended: true) },
                makeKey("Home", weight: 1, look: .plain) { self.dispatchSpecial(0x47, extended: true) },
                makeKey("End", weight: 1, look: .plain) { self.dispatchSpecial(0x4f, extended: true) },
            ])
            keyboardRows.append(["-", "/", ":", ";", "(", ")", "$", "&", "@", "\\"].map { symbol in
                makeKey(symbol, weight: 1, look: .plain) { NativeCore.text(symbol) }
            })
            var punctuation = [".", ",", "?", "!", "'", "\"", "_", "[", "]"].map { symbol in
                makeKey(symbol, weight: 1, look: .plain) { NativeCore.text(symbol) }
            }
            punctuation.append(makeKey(s.kbBackspace, weight: 1.25, look: .plain) { self.sendScanTap(0x0e) })
            keyboardRows.append(punctuation)
            keyboardRows.append([
                makeKey(s.kbLetters, weight: 1.3, look: .plain) {
                    self.keyboardSymbols = false
                    self.refreshKeyboard()
                },
                makeKey(s.kbCtrl, weight: 1.15, look: keyboardCtrl ? .active : .plain) {
                    self.keyboardCtrl.toggle()
                    self.refreshKeyboard()
                },
                makeKey(s.kbAlt, weight: 1.05, look: keyboardAlt ? .active : .plain) {
                    self.keyboardAlt.toggle()
                    self.refreshKeyboard()
                },
                makeKey(s.kbCopy, weight: 1.25, look: .plain) { self.sendCtrlChord(0x2e) },
                makeKey(s.kbPaste, weight: 1.25, look: .plain) { self.sendCtrlChord(0x2f) },
                makeKey(s.kbSelectAll, weight: 1.25, look: .plain) { self.sendCtrlChord(0x1e) },
                makeKey(s.kbUndo, weight: 1.25, look: .plain) { self.sendCtrlChord(0x2c) },
                makeKey(s.kbEnter, weight: 1.35, look: .primary) { self.dispatchSpecial(0x1c, extended: false) },
                makeKey(s.kbCollapse, weight: 1.15, look: .plain) { self.setKeyboardVisible(false) },
            ])
            return
        }

        // Letter page
        keyboardRows.append("1234567890".map { character in
            makeKey(String(character), weight: 1, look: .plain) { self.dispatchCharKey(String(character)) }
        })
        for line in ["QWERTYUIOP", "ASDFGHJKL", "ZXCVBNM"] {
            let letters = line.map { character -> Key in
                let shown = keyboardShift ? String(character) : character.lowercased()
                return makeKey(shown, weight: 1, look: .plain) { self.dispatchCharKey(String(character)) }
            }
            if line == "ZXCVBNM" {
                var row = [makeKey(keyboardShift ? s.kbShiftOn : s.kbShift, weight: 1.45, look: keyboardShift ? .active : .plain) {
                    self.keyboardShift.toggle()
                    self.refreshKeyboard()
                }]
                row.append(contentsOf: letters)
                row.append(makeKey(s.kbBackspace, weight: 1.45, look: .plain) { self.sendScanTap(0x0e) })
                keyboardRows.append(row)
            } else {
                keyboardRows.append(letters)
            }
        }
        keyboardRows.append([
            makeKey(s.kbSymbols, weight: 1.2, look: .plain) {
                self.keyboardSymbols = true
                self.refreshKeyboard()
            },
            makeKey(s.kbCtrl, weight: 1.15, look: keyboardCtrl ? .active : .plain) {
                self.keyboardCtrl.toggle()
                self.refreshKeyboard()
            },
            makeKey(s.kbAlt, weight: 1.05, look: keyboardAlt ? .active : .plain) {
                self.keyboardAlt.toggle()
                self.refreshKeyboard()
            },
            makeKey(s.kbText, weight: 1.15, look: .plain) {
                self.setKeyboardVisible(false)
                self.setTextBarVisible(true)
            },
            makeKey(s.kbSpace, weight: 2.4, look: .plain) { self.dispatchSpecial(0x39, extended: false) },
            makeKey("←", weight: 0.85, look: .plain) { self.dispatchSpecial(0x4b, extended: true) },
            makeKey("↑", weight: 0.85, look: .plain) { self.dispatchSpecial(0x48, extended: true) },
            makeKey("↓", weight: 0.85, look: .plain) { self.dispatchSpecial(0x50, extended: true) },
            makeKey("→", weight: 0.85, look: .plain) { self.dispatchSpecial(0x4d, extended: true) },
            makeKey(s.kbEnter, weight: 1.3, look: .primary) { self.dispatchSpecial(0x1c, extended: false) },
            makeKey(s.kbCollapse, weight: 1.15, look: .plain) { self.setKeyboardVisible(false) },
        ])
    }

    /// Places the keys for the current width; they carry no constraints of their own.
    private func layoutKeyboard() {
        guard allowControl, keyboardVisible else { return }
        let compact = view.bounds.width > view.bounds.height
        let keyHeight: CGFloat = compact ? 34 : 41
        let rowGap: CGFloat = compact ? 4 : 5
        let inner = view.bounds.width - 16 - 12
        var y: CGFloat = 8
        for (index, row) in keyboardRows.enumerated() {
            if index > 0 { y += rowGap }
            let usable = inner - 4 - 4 * CGFloat(row.count - 1)
            let total = row.reduce(0) { $0 + $1.weight }
            var x: CGFloat = 2
            for key in row {
                let width = (usable * key.weight / total).rounded()
                key.button.frame = CGRect(x: x, y: y, width: width, height: keyHeight)
                x += width + 4
            }
            y += keyHeight
        }

        let safe = view.safeAreaInsets
        keyboardPanel.frame = CGRect(x: 8, y: view.bounds.height - max(8, safe.bottom) - (y + 8),
                                     width: view.bounds.width - 16, height: y + 8)
        keyboardBoard.frame = CGRect(x: 6, y: 0, width: keyboardPanel.bounds.width - 12, height: keyboardPanel.bounds.height)
        view.bringSubviewToFront(keyboardPanel)
    }

    // MARK: - Key dispatch

    /// PS/2 set 1 scan code of an ASCII letter or digit.
    private static func scanCode(forAscii upper: String) -> Int {
        switch upper {
        case "1": return 0x02
        case "2": return 0x03
        case "3": return 0x04
        case "4": return 0x05
        case "5": return 0x06
        case "6": return 0x07
        case "7": return 0x08
        case "8": return 0x09
        case "9": return 0x0a
        case "0": return 0x0b
        case "Q": return 0x10
        case "W": return 0x11
        case "E": return 0x12
        case "R": return 0x13
        case "T": return 0x14
        case "Y": return 0x15
        case "U": return 0x16
        case "I": return 0x17
        case "O": return 0x18
        case "P": return 0x19
        case "A": return 0x1e
        case "S": return 0x1f
        case "D": return 0x20
        case "F": return 0x21
        case "G": return 0x22
        case "H": return 0x23
        case "J": return 0x24
        case "K": return 0x25
        case "L": return 0x26
        case "Z": return 0x2c
        case "X": return 0x2d
        case "C": return 0x2e
        case "V": return 0x2f
        case "B": return 0x30
        case "N": return 0x31
        case "M": return 0x32
        default: return 0
        }
    }

    private func sendScanTap(_ scan: Int, extended: Bool = false) {
        NativeCore.key(scan: scan, extended: extended, down: true)
        NativeCore.key(scan: scan, extended: extended, down: false)
    }

    private func sendCtrlChord(_ keyScan: Int) {
        NativeCore.key(scan: 0x1d, extended: false, down: true)
        NativeCore.key(scan: keyScan, extended: false, down: true)
        NativeCore.key(scan: keyScan, extended: false, down: false)
        NativeCore.key(scan: 0x1d, extended: false, down: false)
    }

    /// One key, wrapped in whichever of Ctrl, Alt and Shift are latched; they unlatch after it.
    private func dispatchSpecial(_ scan: Int, extended: Bool) {
        let ctrl = keyboardCtrl
        let alt = keyboardAlt
        let shift = keyboardShift
        if ctrl { NativeCore.key(scan: 0x1d, extended: false, down: true) }
        if alt { NativeCore.key(scan: 0x38, extended: false, down: true) }
        if shift { NativeCore.key(scan: 0x2a, extended: false, down: true) }
        NativeCore.key(scan: scan, extended: extended, down: true)
        NativeCore.key(scan: scan, extended: extended, down: false)
        if shift { NativeCore.key(scan: 0x2a, extended: false, down: false) }
        if alt { NativeCore.key(scan: 0x38, extended: false, down: false) }
        if ctrl { NativeCore.key(scan: 0x1d, extended: false, down: false) }
        if ctrl || alt || shift {
            keyboardCtrl = false
            keyboardAlt = false
            keyboardShift = false
            refreshKeyboard()
        }
    }

    /// A letter or digit key: its text as typed, or a chord with the latched Ctrl or Alt.
    private func dispatchCharKey(_ upper: String) {
        if keyboardCtrl || keyboardAlt {
            let scan = Self.scanCode(forAscii: upper)
            if scan != 0 { dispatchSpecial(scan, extended: false) }
            return
        }
        NativeCore.text(keyboardShift ? upper : upper.lowercased())
        if keyboardShift {
            keyboardShift = false
            refreshKeyboard()
        }
    }

    // MARK: - Picture

    /// A fresh display layer; it only decodes from the next keyframe on.
    private func replaceVideo() {
        video?.removeFromSuperview()
        let fresh = VideoDisplayView(frame: overlay.fitRect)
        fresh.onFlushed = { _ in try? NativeCore.requestKeyframe() }
        view.insertSubview(fresh, belowSubview: overlay)
        videoLock.locked { videoView = fresh }
        overlay.setNeedsDisplay()
    }

    // MARK: - Decoder

    private func startDecoder() {
        guard worker == nil else { return }
        running.set(true)
        // A fresh decoder can only start from a keyframe.
        try? NativeCore.requestKeyframe()
        let thread = Thread { [weak self] in self?.decodeLoop() }
        thread.name = "nm-video-decoder"
        thread.qualityOfService = .userInteractive
        worker = thread
        thread.start()
    }

    /// Ends the decode loop. It lets go of the controller once `nextFrame` returns.
    private func stopDecoder() {
        running.set(false)
        worker = nil
    }

    /// Pulls frames from the core and feeds the display layer, reconnecting when the
    /// session drops. Runs until `stopDecoder`.
    private func decodeLoop() {
        var fed = 0
        var shown = 0
        var starved = 0
        var waitingSince: TimeInterval?
        var last = ProcessInfo.processInfo.systemUptime
        var ended = false

        while running.value {
            // Never pull a frame the decoder cannot take: a dropped one would break the picture until the next keyframe.
            while running.value, video?.isReady != true {
                let now = ProcessInfo.processInfo.systemUptime
                if waitingSince == nil {
                    waitingSince = now
                    try? NativeCore.requestKeyframe()
                } else if let since = waitingSince, now - since >= 3 {
                    // The layer stopped taking frames altogether: replace it.
                    onMain { self.replaceVideo() }
                    waitingSince = nil
                    fed = 0
                    shown = 0
                }
                Thread.sleep(forTimeInterval: 0.004)
            }
            waitingSince = nil
            guard running.value else { break }

            let packet: Data
            do {
                guard let data = try NativeCore.nextFrame() else { continue }
                packet = data
            } catch {
                var restored = false
                for (index, delay) in [1.0, 2.0, 4.0].enumerated() {
                    if !running.value { break }
                    setStatus(s.viewerReconnecting(prefix: titlePrefix, attempt: index + 1))
                    Thread.sleep(forTimeInterval: delay)
                    if !running.value { break }
                    if (try? NativeCore.reconnectView()) != nil {
                        restored = true
                        break
                    }
                }
                if !running.value { break }
                if !restored {
                    ended = true
                    break
                }
                video?.flush(needsKeyframe: false)
                fed = 0
                shown = 0
                starved = 0
                last = ProcessInfo.processInfo.systemUptime
                continue
            }

            if packet.count > 9, let video {
                fed += 1
                let pts = packet.prefix(8).reduce(Int64(0)) { $0 << 8 | Int64($1) }
                let keyframe = packet[packet.startIndex + 8] != 0
                let body = packet.subdata(in: (packet.startIndex + 9)..<packet.endIndex)
                if video.enqueue(body, ptsUs: pts, keyframe: keyframe) {
                    shown += 1
                } else {
                    try? NativeCore.requestKeyframe()
                }
            }

            let now = ProcessInfo.processInfo.systemUptime
            if now - last >= 1 {
                let fps = Double(shown) / (now - last)
                let path = NativeCore.pathInfo() ?? s.viewerSelectingPath
                // Frames went in but nothing came out: ask for a keyframe and, if the
                // decoder stays silent, replace it instead of showing 0 fps.
                let recovering = fed > 0 && shown == 0
                if recovering {
                    starved += 1
                    try? NativeCore.requestKeyframe()
                    if starved >= 3 {
                        onMain { self.replaceVideo() }
                        starved = 0
                    }
                } else {
                    starved = 0
                }
                let suffix = recovering ? s.viewerResyncing : ""
                setStatus(s.viewerStatusFormat(prefix: titlePrefix, width: videoWidth, height: videoHeight, fps: fps,
                                               path: path, suffix: suffix))
                fed = 0
                shown = 0
                last = now
            }
        }

        // A replaced layer only pauses the picture; the session itself ends with the
        // window or with a stream that could not be resumed. In the latter case the
        // reason stays readable for a moment before the window closes.
        guard ended else { return }
        setStatus(s.viewerDisconnected(prefix: titlePrefix))
        Thread.sleep(forTimeInterval: 2.5)
        if running.value { onMain { self.close() } }
    }

    private func setStatus(_ text: String) {
        onMain { [weak self] in self?.statusLabel.text = text }
    }

    // MARK: - Close

    private func close() {
        stopDecoder()
        guard !sessionClosed else { return }
        sessionClosed = true
        try? NativeCore.closeView()
        onClose()
    }
}

/// A boolean other threads read while one changes it.
private final class Flag {
    private let lock = NSLock()
    private var stored = false

    var value: Bool { lock.locked { stored } }

    func set(_ value: Bool) { lock.locked { stored = value } }
}

/// A label whose glass background leaves a margin around the text.
private final class ToastLabel: UILabel {
    private let insets = UIEdgeInsets(top: 10, left: 16, bottom: 10, right: 16)

    override func drawText(in rect: CGRect) {
        super.drawText(in: rect.inset(by: insets))
    }

    override var intrinsicContentSize: CGSize {
        let size = super.intrinsicContentSize
        return CGSize(width: size.width + insets.left + insets.right, height: size.height + insets.top + insets.bottom)
    }
}
