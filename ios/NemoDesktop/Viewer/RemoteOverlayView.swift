import UIKit

/// The layer above the picture: two-finger zoom and pan, single-finger pan or direct
/// drag, and the floating mouse with left button, right button, wheel and move handle.
/// A touch-for-touch port of Android's `RemoteOverlayView`.
final class RemoteOverlayView: UIView {
    /// Remote frame size.
    var videoWidth = 0 { didSet { updateTransform() } }
    var videoHeight = 0 { didSet { updateTransform() } }
    var allowControl = false
    var floatingMouseVisible = true { didSet { setNeedsDisplay() } }
    /// Fill the screen instead of fitting the picture into it.
    var fillRemote = false { didSet { updateTransform() } }
    /// Top inset kept free of the system (notch, status bar).
    var safeTop: CGFloat = 0 { didSet { setNeedsDisplay() } }
    /// Labels of the three mouse areas, in the current language.
    var labels = (left: "L", right: "R", move: "Move") { didSet { setNeedsDisplay() } }

    /// The rectangle the picture is drawn in, after every zoom or pan change.
    var onTransform: ((CGRect) -> Void)?
    /// The user hid the floating mouse with its close badge.
    var onHideMouse: (() -> Void)?

    private(set) var userZoom: CGFloat = 1
    private(set) var fitRect = CGRect.zero

    private var panX: CGFloat = 0
    private var panY: CGFloat = 0
    private var maxPanX: CGFloat = 0
    private var maxPanY: CGFloat = 0
    /// Bottom strip covered by the keyboard or the text bar.
    private var overlayHeight: CGFloat = 0

    // Floating mouse geometry
    private var mousePanel = CGRect.zero
    private var mouseShell = UIBezierPath()
    private var seamPath = UIBezierPath()
    private var wheelRect = CGRect.zero
    private var movePillRect = CGRect.zero
    private var closeBadgeRect = CGRect.zero
    private var cursorArrow = UIBezierPath()

    // Cursor position, normalized to 0...65535 of the remote screen
    private var cursorX = 32767
    private var cursorY = 32767

    // Gesture state
    private var active: [UITouch: CGPoint] = [:]
    /// A finger is still down after a two-finger gesture; it does nothing until it lifts.
    private var residual = false
    private var multiGesture = false
    private var prevMidX: CGFloat = 0
    private var prevMidY: CGFloat = 0
    private var prevSpan: CGFloat = 0
    private var twoFingerStart: TimeInterval = 0
    private var twoFingerMoved = false

    private var buttonGesture = false
    /// 1 = left, 2 = right
    private var heldButton = 0
    private var wheelGesture = false
    private var wheelDragged = false
    private var wheelAccumDy: CGFloat = 0
    private var cursorMoveGesture = false
    private var viewportPanGesture = false
    private var directDragGesture = false
    private var canvasGesture = false
    private var canvasDragged = false

    private var downTouch = CGPoint.zero
    private var lastTouch = CGPoint.zero
    private var lastMoveSend: TimeInterval = 0

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .clear
        isOpaque = false
        isMultipleTouchEnabled = true
    }

    required init?(coder: NSCoder) { fatalError("RemoteOverlayView is created in code") }

    override func layoutSubviews() {
        super.layoutSubviews()
        updateTransform()
    }

    // MARK: - Viewport

    private var visibleHeight: CGFloat { max(bounds.height - overlayHeight, 140) }

    private var baseScale: CGFloat {
        guard bounds.width > 0, bounds.height > 0, videoWidth > 0, videoHeight > 0 else { return 1 }
        let sx = bounds.width / CGFloat(videoWidth)
        let sy = bounds.height / CGFloat(videoHeight)
        return fillRemote ? max(sx, sy) : min(sx, sy)
    }

    var isTransformed: Bool { userZoom > 1.02 || abs(panX) > 2 || abs(panY) > 2 }

    private var canPan: Bool { maxPanX > 2 || maxPanY > 2 }

    func resetViewport() {
        userZoom = 1
        panX = 0
        panY = 0
        updateTransform()
    }

    /// Reserves `height` points at the bottom, where the keyboard or the text bar sits.
    func setOverlayHeight(_ height: CGFloat) {
        guard overlayHeight != height else { return }
        overlayHeight = height
        updateTransform()
        if height > 0 { focusCursorInVisibleBand() }
        setNeedsDisplay()
    }

    private func updateTransform() {
        guard bounds.width > 0, bounds.height > 0, videoWidth > 0, videoHeight > 0 else { return }
        let scale = baseScale * userZoom
        let drawnW = CGFloat(videoWidth) * scale
        let drawnH = CGFloat(videoHeight) * scale

        maxPanX = max(0, (drawnW - bounds.width) / 2)
        let extraBottomPan: CGFloat = overlayHeight > 0 ? overlayHeight : 0
        maxPanY = max(0, (drawnH - visibleHeight) / 2) + extraBottomPan / 2

        panX = clamp(panX, -maxPanX, maxPanX)
        let minPanY = -max(0, (drawnH - bounds.height) / 2) - extraBottomPan
        let maxPositivePanY = max(0, (drawnH - bounds.height) / 2)
        panY = clamp(panY, minPanY, maxPositivePanY)

        let left = (bounds.width - drawnW) / 2 + panX
        let top = (bounds.height - drawnH) / 2 + panY
        fitRect = CGRect(x: left, y: top, width: drawnW, height: drawnH)
        onTransform?(fitRect)
        setNeedsDisplay()
    }

    private func clamp(_ value: CGFloat, _ lower: CGFloat, _ upper: CGFloat) -> CGFloat {
        min(max(value, lower), upper)
    }

    private func screenToRemote(_ point: CGPoint) -> (x: Int, y: Int) {
        let w = max(fitRect.width, 1)
        let h = max(fitRect.height, 1)
        let nx = Int((clamp((point.x - fitRect.minX) / w, 0, 1) * 65535).rounded())
        let ny = Int((clamp((point.y - fitRect.minY) / h, 0, 1) * 65535).rounded())
        return (nx, ny)
    }

    private func remoteToScreenX(_ remote: Int) -> CGFloat { fitRect.minX + fitRect.width * CGFloat(remote) / 65535 }
    private func remoteToScreenY(_ remote: Int) -> CGFloat { fitRect.minY + fitRect.height * CGFloat(remote) / 65535 }

    private func focusCursorInVisibleBand() {
        let cy = remoteToScreenY(cursorY)
        let safeBottom = visibleHeight - 26
        if cy > safeBottom {
            panY -= cy - safeBottom
            updateTransform()
        } else if cy < safeTop + 56 {
            panY += safeTop + 56 - cy
            updateTransform()
        }
    }

    private func keepCursorInVisibleViewport() {
        guard canPan else { return }
        let cx = remoteToScreenX(cursorX)
        let cy = remoteToScreenY(cursorY)
        let marginX: CGFloat = 36
        let marginTop = safeTop + 52
        let marginBottom = visibleHeight - 36
        var changed = false
        if cx < marginX {
            panX += marginX - cx
            changed = true
        } else if cx > bounds.width - marginX {
            panX -= cx - (bounds.width - marginX)
            changed = true
        }
        if cy < marginTop {
            panY += marginTop - cy
            changed = true
        } else if cy > marginBottom {
            panY -= cy - marginBottom
            changed = true
        }
        if changed { updateTransform() }
    }

    // MARK: - Floating mouse geometry

    private func computeMouseGeometry() {
        let cx = remoteToScreenX(cursorX)
        let cy = remoteToScreenY(cursorY)
        let visH = visibleHeight
        let pad: CGFloat = 8
        let mouseW = min(64, max(52, bounds.width - pad * 2))
        let mouseH = min(88, max(72, visH - pad * 2))

        var left = cx + 14
        var flippedLeft = false
        if left + mouseW + 12 > bounds.width - pad {
            left = cx - 14 - mouseW
            flippedLeft = true
        }
        var top = cy + 10
        if top + mouseH > visH - pad { top = cy - mouseH - 8 }
        left = clamp(left, pad, max(pad, bounds.width - pad - mouseW))
        top = clamp(top, safeTop + pad, max(safeTop + pad, visH - pad - mouseH))
        mousePanel = CGRect(x: left, y: top, width: mouseW, height: mouseH)
        mouseShell = shell(mousePanel, topRadius: mouseW * 0.44, bottomRadius: mouseW * 0.48)

        // Wheel capsule in the middle of the top buttons
        let splitY = top + mouseH * 0.52
        wheelRect = CGRect(x: mousePanel.midX - 6.5, y: top + 10, width: 13, height: 26)

        // Seam between the buttons, and between buttons and the move handle
        seamPath = UIBezierPath()
        seamPath.move(to: CGPoint(x: mousePanel.midX, y: top + 2))
        seamPath.addLine(to: CGPoint(x: mousePanel.midX, y: splitY))
        seamPath.move(to: CGPoint(x: left + 3, y: splitY))
        seamPath.addLine(to: CGPoint(x: mousePanel.maxX - 3, y: splitY))

        movePillRect = CGRect(x: left + 8, y: splitY + 7, width: mouseW - 16, height: top + mouseH - 8 - (splitY + 7))

        // Close badge on the outer top corner
        let badgeR: CGFloat = 11
        let badgeCx = flippedLeft ? left - 2 : mousePanel.maxX + 2
        let badgeCy = top + 2
        closeBadgeRect = CGRect(x: badgeCx - badgeR, y: badgeCy - badgeR, width: badgeR * 2, height: badgeR * 2)

        // Cursor arrow with its tip exactly on the cursor
        cursorArrow = UIBezierPath()
        cursorArrow.move(to: CGPoint(x: cx, y: cy))
        cursorArrow.addLine(to: CGPoint(x: cx, y: cy + 17))
        cursorArrow.addLine(to: CGPoint(x: cx + 4.4, y: cy + 13.2))
        cursorArrow.addLine(to: CGPoint(x: cx + 7.4, y: cy + 19.5))
        cursorArrow.addLine(to: CGPoint(x: cx + 10.2, y: cy + 18.1))
        cursorArrow.addLine(to: CGPoint(x: cx + 7.2, y: cy + 12.1))
        cursorArrow.addLine(to: CGPoint(x: cx + 12.6, y: cy + 12.1))
        cursorArrow.close()
    }

    /// A rounded rectangle whose top and bottom corners have different radii.
    private func shell(_ rect: CGRect, topRadius: CGFloat, bottomRadius: CGFloat) -> UIBezierPath {
        let path = UIBezierPath()
        path.move(to: CGPoint(x: rect.minX, y: rect.minY + topRadius))
        path.addArc(withCenter: CGPoint(x: rect.minX + topRadius, y: rect.minY + topRadius), radius: topRadius,
                    startAngle: .pi, endAngle: .pi * 1.5, clockwise: true)
        path.addArc(withCenter: CGPoint(x: rect.maxX - topRadius, y: rect.minY + topRadius), radius: topRadius,
                    startAngle: .pi * 1.5, endAngle: 0, clockwise: true)
        path.addLine(to: CGPoint(x: rect.maxX, y: rect.maxY - bottomRadius))
        path.addArc(withCenter: CGPoint(x: rect.maxX - bottomRadius, y: rect.maxY - bottomRadius), radius: bottomRadius,
                    startAngle: 0, endAngle: .pi / 2, clockwise: true)
        path.addArc(withCenter: CGPoint(x: rect.minX + bottomRadius, y: rect.maxY - bottomRadius), radius: bottomRadius,
                    startAngle: .pi / 2, endAngle: .pi, clockwise: true)
        path.close()
        return path
    }

    private func rgba(_ red: CGFloat, _ green: CGFloat, _ blue: CGFloat, _ alpha: CGFloat) -> UIColor {
        UIColor(red: red / 255, green: green / 255, blue: blue / 255, alpha: alpha / 255)
    }

    /// Draws `text` horizontally centered on `x` with its baseline at `baseline`.
    private func drawLabel(_ text: String, center x: CGFloat, baseline: CGFloat, size: CGFloat, color: UIColor) {
        let width = width(of: text, size: size)
        (text as NSString).draw(at: CGPoint(x: x - width / 2, y: baseline - artFont(size).ascender), withAttributes: attributes(size, color))
    }

    /// Draws `text` centered on `center`.
    private func drawLabel(_ text: String, at center: CGPoint, size: CGFloat, color: UIColor) {
        let width = width(of: text, size: size)
        let font = artFont(size)
        (text as NSString).draw(at: CGPoint(x: center.x - width / 2, y: center.y - (font.ascender - font.descender) / 2),
                                withAttributes: attributes(size, color))
    }

    private func artFont(_ size: CGFloat) -> UIFont {
        UIFont(name: "YuppySC-Regular", size: size) ?? .systemFont(ofSize: size, weight: .semibold)
    }

    private func attributes(_ size: CGFloat, _ color: UIColor) -> [NSAttributedString.Key: Any] {
        [.font: artFont(size), .foregroundColor: color]
    }

    private func width(of text: String, size: CGFloat) -> CGFloat {
        (text as NSString).size(withAttributes: attributes(size, .black)).width
    }

    override func draw(_ rect: CGRect) {
        guard allowControl, floatingMouseVisible, fitRect.width >= 2, let ctx = UIGraphicsGetCurrentContext() else { return }
        computeMouseGeometry()

        let left = mousePanel.minX
        let top = mousePanel.minY
        let right = mousePanel.maxX
        let bottom = mousePanel.maxY
        let midX = mousePanel.midX
        let splitY = top + mousePanel.height * 0.52

        // 1. Soft drop shadow
        ctx.saveGState()
        ctx.translateBy(x: 0, y: 3)
        ctx.setFillColor(rgba(14, 24, 46, 64).cgColor)
        ctx.addPath(mouseShell.cgPath)
        ctx.fillPath(using: .nonZero)
        ctx.restoreGState()

        // 2. Frosted white body
        ctx.saveGState()
        ctx.addPath(mouseShell.cgPath)
        ctx.clip(using: .nonZero)
        let colors = [rgba(255, 255, 255, 236).cgColor, rgba(228, 238, 250, 218).cgColor] as CFArray
        if let gradient = CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: colors, locations: [0, 1]) {
            ctx.drawLinearGradient(gradient, start: CGPoint(x: left, y: top), end: CGPoint(x: right, y: bottom), options: [])
        }

        // 3. Press highlights
        if buttonGesture, heldButton == 1 {
            ctx.setFillColor(rgba(200, 244, 224, 180).cgColor)
            ctx.fill(CGRect(x: left, y: top, width: midX - left, height: splitY - top))
        } else if buttonGesture, heldButton == 2 {
            ctx.setFillColor(rgba(204, 228, 255, 180).cgColor)
            ctx.fill(CGRect(x: midX, y: top, width: right - midX, height: splitY - top))
        } else if cursorMoveGesture {
            ctx.setFillColor(rgba(214, 236, 255, 165).cgColor)
            ctx.fill(CGRect(x: left, y: splitY, width: right - left, height: bottom - splitY))
        }
        ctx.restoreGState()

        // 4. Specular border and seams
        ctx.addPath(mouseShell.cgPath)
        ctx.setStrokeColor(rgba(255, 255, 255, 245).cgColor)
        ctx.setLineWidth(1.3)
        ctx.strokePath()
        ctx.addPath(seamPath.cgPath)
        ctx.setStrokeColor(rgba(20, 28, 43, 56).cgColor)
        ctx.setLineWidth(1)
        ctx.strokePath()

        // 5. Scroll wheel
        let wheel = UIBezierPath(roundedRect: wheelRect, cornerRadius: wheelRect.width / 2)
        ctx.addPath(wheel.cgPath)
        ctx.setFillColor(wheelGesture ? rgba(10, 122, 255, 255).cgColor : rgba(240, 245, 252, 225).cgColor)
        ctx.fillPath()
        ctx.addPath(wheel.cgPath)
        ctx.setStrokeColor(wheelGesture ? UIColor.white.cgColor : rgba(75, 89, 110, 120).cgColor)
        ctx.setLineWidth(1)
        ctx.strokePath()

        // Wheel notches
        ctx.setStrokeColor(wheelGesture ? UIColor.white.cgColor : rgba(75, 89, 110, 135).cgColor)
        for step in -1...1 {
            let ny = wheelRect.midY + CGFloat(step) * 4
            ctx.move(to: CGPoint(x: wheelRect.minX + 3, y: ny))
            ctx.addLine(to: CGPoint(x: wheelRect.maxX - 3, y: ny))
        }
        ctx.strokePath()

        // 6. Labels: left, right, move
        let ink = UIColor(red: 20 / 255, green: 28 / 255, blue: 43 / 255, alpha: 1)
        let muted = UIColor(red: 75 / 255, green: 89 / 255, blue: 110 / 255, alpha: 1)
        let leftPressed = buttonGesture && heldButton == 1
        let rightPressed = buttonGesture && heldButton == 2
        drawLabel(labels.left, center: (left + wheelRect.minX) / 2, baseline: top + (splitY - top) * 0.62, size: 11,
                  color: leftPressed ? UIColor(red: 15 / 255, green: 138 / 255, blue: 95 / 255, alpha: 1) : ink)
        drawLabel(labels.right, center: (wheelRect.maxX + right) / 2, baseline: top + (splitY - top) * 0.62, size: 11,
                  color: rightPressed ? UIColor(red: 10 / 255, green: 122 / 255, blue: 1, alpha: 1) : ink)

        ctx.addPath(UIBezierPath(roundedRect: movePillRect, cornerRadius: movePillRect.height / 2).cgPath)
        ctx.setFillColor(cursorMoveGesture ? rgba(10, 122, 255, 235).cgColor : rgba(232, 240, 252, 175).cgColor)
        ctx.fillPath()
        drawLabel(labels.move, at: CGPoint(x: movePillRect.midX, y: movePillRect.midY), size: 10.5,
                  color: cursorMoveGesture ? .white : muted)

        // 7. Close badge
        ctx.addEllipse(in: closeBadgeRect)
        ctx.setFillColor(rgba(255, 255, 255, 235).cgColor)
        ctx.fillPath()
        ctx.addEllipse(in: closeBadgeRect)
        ctx.setStrokeColor(rgba(75, 89, 110, 110).cgColor)
        ctx.setLineWidth(1)
        ctx.strokePath()
        drawLabel("×", at: CGPoint(x: closeBadgeRect.midX, y: closeBadgeRect.midY), size: 11.5, color: muted)

        // 8. Cursor arrow
        ctx.addPath(cursorArrow.cgPath)
        ctx.setFillColor(UIColor.white.cgColor)
        ctx.fillPath()
        ctx.addPath(cursorArrow.cgPath)
        ctx.setStrokeColor(ink.cgColor)
        ctx.setLineWidth(1.4)
        ctx.strokePath()
    }

    private var closeHit: CGRect { closeBadgeRect.insetBy(dx: -5, dy: -5) }
    private var wheelHit: CGRect { wheelRect.insetBy(dx: -5, dy: -4) }

    // MARK: - Touches

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        for touch in touches { active[touch] = touch.location(in: self) }
        if active.count == 1, let touch = touches.first {
            fingerDown(at: active[touch] ?? .zero, time: touch.timestamp)
        } else if active.count == 2 {
            fingerPairDown(time: touches.first?.timestamp ?? 0)
        }
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        for touch in touches { active[touch] = touch.location(in: self) }
        guard let touch = touches.first else { return }
        if multiGesture, active.count >= 2 {
            fingerPairMoved(time: touch.timestamp)
        } else if active.count == 1, !residual {
            fingerMoved(to: active[touch] ?? .zero, time: touch.timestamp)
        }
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        fingersLifted(touches, cancelled: false)
    }

    override func touchesCancelled(_ touches: Set<UITouch>?, with event: UIEvent?) {
        fingersLifted(touches ?? [], cancelled: true)
    }

    private func fingersLifted(_ touches: Set<UITouch>, cancelled: Bool) {
        if multiGesture, !cancelled, let touch = touches.first {
            fingerPairLifted(time: touch.timestamp)
        }
        let wasMulti = multiGesture
        multiGesture = false
        let last = touches.first?.location(in: self) ?? lastTouch
        for touch in touches { active[touch] = nil }
        if active.isEmpty {
            fingerUp(at: last, cancelled: cancelled)
        } else if wasMulti {
            residual = true
        }
    }

    private func fingerDown(at point: CGPoint, time: TimeInterval) {
        downTouch = point
        lastTouch = point
        residual = false
        multiGesture = false
        buttonGesture = false
        wheelGesture = false
        wheelDragged = false
        wheelAccumDy = 0
        cursorMoveGesture = false
        viewportPanGesture = false
        directDragGesture = false
        canvasGesture = false
        canvasDragged = false

        if allowControl, floatingMouseVisible {
            computeMouseGeometry()
            if closeHit.contains(point) {
                floatingMouseVisible = false
                onHideMouse?()
                return
            }
            if wheelHit.contains(point) {
                wheelGesture = true
                setNeedsDisplay()
                return
            }
            if mousePanel.contains(point) {
                let splitY = mousePanel.minY + mousePanel.height * 0.52
                if point.y >= splitY {
                    cursorMoveGesture = true
                } else if point.x < mousePanel.midX {
                    buttonGesture = true
                    heldButton = 1
                    NativeCore.mouse(x: cursorX, y: cursorY, action: 1)
                } else {
                    buttonGesture = true
                    heldButton = 2
                    NativeCore.mouse(x: cursorX, y: cursorY, action: 3)
                }
                setNeedsDisplay()
                return
            }
        }
        canvasGesture = true
    }

    private func fingerPairDown(time: TimeInterval) {
        if buttonGesture { releaseHeldButton() }
        if directDragGesture {
            NativeCore.mouse(x: cursorX, y: cursorY, action: 2)
            directDragGesture = false
        }
        wheelGesture = false
        cursorMoveGesture = false
        viewportPanGesture = false
        canvasGesture = false
        multiGesture = true
        twoFingerStart = time
        twoFingerMoved = false
        let (midX, midY, span) = pairMetrics()
        prevMidX = midX
        prevMidY = midY
        prevSpan = max(span, 1)
        setNeedsDisplay()
    }

    /// Midpoint and distance of the two fingers on screen.
    private func pairMetrics() -> (midX: CGFloat, midY: CGFloat, span: CGFloat) {
        let points = Array(active.values)
        guard points.count >= 2 else { return (prevMidX, prevMidY, max(prevSpan, 1)) }
        let midX = (points[0].x + points[1].x) / 2
        let midY = (points[0].y + points[1].y) / 2
        return (midX, midY, hypot(points[0].x - points[1].x, points[0].y - points[1].y))
    }

    private func fingerPairMoved(time: TimeInterval) {
        let (midX, midY, span) = pairMetrics()
        let dMidX = midX - prevMidX
        let dMidY = midY - prevMidY
        if abs(span - prevSpan) > 5 || hypot(dMidX, dMidY) > 6 {
            twoFingerMoved = true
        }
        let oldZoom = userZoom
        let newZoom = clamp(oldZoom * (span / prevSpan), 1, 4)
        let ratio = newZoom / oldZoom
        let centerX = bounds.width / 2
        let centerY = bounds.height / 2
        panX = (panX - (midX - centerX)) * ratio + (midX - centerX) + dMidX
        panY = (panY - (midY - centerY)) * ratio + (midY - centerY) + dMidY
        userZoom = newZoom
        prevMidX = midX
        prevMidY = midY
        prevSpan = max(span, 1)
        updateTransform()
    }

    /// Two fingers that neither moved nor stayed: a right click between them.
    private func fingerPairLifted(time: TimeInterval) {
        if allowControl, !twoFingerMoved, time - twoFingerStart < 0.28 {
            let (rx, ry) = screenToRemote(CGPoint(x: prevMidX, y: prevMidY))
            cursorX = rx
            cursorY = ry
            NativeCore.mouse(x: rx, y: ry, action: 3)
            NativeCore.mouse(x: rx, y: ry, action: 4)
            UIImpactFeedbackGenerator(style: .rigid).impactOccurred()
            setNeedsDisplay()
        }
    }

    private func fingerMoved(to point: CGPoint, time: TimeInterval) {
        let dx = point.x - lastTouch.x
        let dy = point.y - lastTouch.y
        lastTouch = point

        if wheelGesture {
            if abs(point.y - downTouch.y) > 4 { wheelDragged = true }
            wheelAccumDy += dy
            let step: CGFloat = 16
            while abs(wheelAccumDy) >= step {
                let direction = wheelAccumDy > 0 ? -1 : 1
                wheelAccumDy -= wheelAccumDy > 0 ? step : -step
                NativeCore.wheel(x: cursorX, y: cursorY, delta: direction * 120)
            }
            return
        }

        if cursorMoveGesture || (buttonGesture && heldButton != 0) {
            let w = max(fitRect.width, 1)
            let h = max(fitRect.height, 1)
            let gain: CGFloat = cursorMoveGesture ? 1.15 : 1
            cursorX = Int(clamp((CGFloat(cursorX) + (dx * gain / w * 65535).rounded()), 0, 65535))
            cursorY = Int(clamp((CGFloat(cursorY) + (dy * gain / h * 65535).rounded()), 0, 65535))
            if time - lastMoveSend >= 0.01 {
                NativeCore.mouse(x: cursorX, y: cursorY, action: 0)
                lastMoveSend = time
            }
            keepCursorInVisibleViewport()
            setNeedsDisplay()
            return
        }

        if canvasGesture {
            let slop: CGFloat = 7
            if !canvasDragged, hypot(point.x - downTouch.x, point.y - downTouch.y) > slop {
                canvasDragged = true
                // With the picture free to pan, a drag pans; with a mouse out, a drag
                // moves the remote pointer directly.
                if canPan || !allowControl || floatingMouseVisible {
                    viewportPanGesture = true
                } else {
                    directDragGesture = true
                    let (rx, ry) = screenToRemote(downTouch)
                    cursorX = rx
                    cursorY = ry
                    NativeCore.mouse(x: cursorX, y: cursorY, action: 1)
                }
            }
            if viewportPanGesture {
                panX += dx
                panY += dy
                updateTransform()
            } else if directDragGesture {
                let (rx, ry) = screenToRemote(point)
                cursorX = rx
                cursorY = ry
                if time - lastMoveSend >= 0.012 {
                    NativeCore.mouse(x: cursorX, y: cursorY, action: 0)
                    lastMoveSend = time
                }
            }
        }
    }

    private func releaseHeldButton() {
        if heldButton == 1 {
            NativeCore.mouse(x: cursorX, y: cursorY, action: 2)
        } else if heldButton == 2 {
            NativeCore.mouse(x: cursorX, y: cursorY, action: 4)
        }
        heldButton = 0
        buttonGesture = false
    }

    private func fingerUp(at point: CGPoint, cancelled: Bool) {
        if wheelGesture {
            if !cancelled, !wheelDragged {
                // A tap on the wheel is a middle click.
                NativeCore.mouse(x: cursorX, y: cursorY, action: 5)
                NativeCore.mouse(x: cursorX, y: cursorY, action: 6)
            }
            wheelGesture = false
            wheelDragged = false
            setNeedsDisplay()
        }
        if buttonGesture {
            releaseHeldButton()
            setNeedsDisplay()
        }
        if cursorMoveGesture {
            NativeCore.mouse(x: cursorX, y: cursorY, action: 0)
            cursorMoveGesture = false
            setNeedsDisplay()
        }
        if directDragGesture {
            NativeCore.mouse(x: cursorX, y: cursorY, action: 2)
            directDragGesture = false
        }
        if canvasGesture, !canvasDragged, !cancelled, allowControl {
            // A tap on the picture is a left click there.
            let (rx, ry) = screenToRemote(point)
            cursorX = rx
            cursorY = ry
            NativeCore.mouse(x: cursorX, y: cursorY, action: 1)
            NativeCore.mouse(x: cursorX, y: cursorY, action: 2)
            setNeedsDisplay()
        }
        viewportPanGesture = false
        canvasGesture = false
        canvasDragged = false
        multiGesture = false
    }
}
