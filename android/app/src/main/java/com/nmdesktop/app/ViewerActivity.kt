package com.nmdesktop.app

import android.app.Activity
import android.content.ClipboardManager
import android.content.Context
import android.content.pm.ActivityInfo
import android.content.res.Configuration
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.SurfaceTexture
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.media.MediaCodec
import android.media.MediaFormat
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.Surface
import android.view.TextureView
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

class ViewerActivity : Activity() {
    private val running = AtomicBoolean(false)
    private val sessionClosed = AtomicBoolean(false)
    private var worker: Thread? = null
    private var decoderSurface: Surface? = null
    private var surfaceReady = false

    private var videoWidth = 0
    private var videoHeight = 0
    private var allowControl = false
    private var remoteName = ""

    private lateinit var artFace: Typeface
    private lateinit var rootContainer: FrameLayout
    private lateinit var textureView: TextureView
    private lateinit var overlayView: RemoteOverlayView

    private lateinit var topHudBar: LinearLayout
    private lateinit var statusView: TextView
    private lateinit var scaleToggleBtn: TextView
    private lateinit var zoomResetBtn: TextView
    private lateinit var hudExpandPill: TextView

    private var bottomDock: LinearLayout? = null
    private var mouseDockBtn: TextView? = null
    private var keyboardDockBtn: TextView? = null
    private var textDockBtn: TextView? = null

    private var keyboardPanel: LinearLayout? = null
    private var inlineTextBar: LinearLayout? = null
    private var inlineInput: EditText? = null

    // Interactive state
    private var cursorX = 32767
    private var cursorY = 32767
    private var floatingMouseVisible = true
    private var fillRemote = false
    private var hudCollapsed = false
    private var keyboardVisible = false
    private var textBarVisible = false
    private var keyboardShift = false
    private var keyboardCtrl = false
    private var keyboardAlt = false
    private var keyboardSymbols = false

    // Safe insets & IME tracking
    private var safeTopPx = 0
    private var safeBottomPx = 0
    private var safeLeftPx = 0
    private var safeRightPx = 0
    private var imeInsetPx = 0

    // Colors matching iOS 27 Liquid Glass White aesthetic
    private val inkColor = Color.rgb(20, 28, 43)
    private val mutedColor = Color.rgb(75, 89, 110)
    private val accentColor = Color.rgb(10, 122, 255)
    private val emeraldColor = Color.rgb(15, 138, 95)
    private val dangerColor = Color.rgb(201, 53, 69)

    private fun dp(value: Float): Int = (value * resources.displayMetrics.density).roundToInt()
    private fun dpF(value: Float): Float = value * resources.displayMetrics.density

    private fun glassBg(alphaWhite: Int = 228, radiusDp: Float = 20f, strokeColor: Int = Color.argb(245, 255, 255, 255)): GradientDrawable =
        GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = dpF(radiusDp)
            setColor(Color.argb(alphaWhite, 255, 255, 255))
            setStroke(dp(1f).coerceAtLeast(1), strokeColor)
        }

    private fun tintedPillBg(color: Int, radiusDp: Float = 15f): GradientDrawable =
        GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = dpF(radiusDp)
            setColor(color)
            setStroke(dp(1f).coerceAtLeast(1), Color.argb(120, 255, 255, 255))
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        videoWidth = intent.getIntExtra("width", 0)
        videoHeight = intent.getIntExtra("height", 0)
        allowControl = intent.getBooleanExtra("allowControl", false)
        remoteName = intent.getStringExtra("remoteName").orEmpty()
        floatingMouseVisible = allowControl

        if (videoWidth !in 1..4096 || videoHeight !in 1..4096 || videoWidth.toLong() * videoHeight > 3840L * 2160) {
            finish()
            return
        }
        if (videoWidth > videoHeight) {
            requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
        }
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        if (Build.VERSION.SDK_INT >= 28) {
            window.attributes = window.attributes.apply {
                layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
            }
        }
        if (Build.VERSION.SDK_INT >= 30) {
            window.setDecorFitsSystemWindows(false)
        }
        artFace = if (Build.VERSION.SDK_INT >= 26) {
            runCatching { resources.getFont(R.font.nmdesk_art) }.getOrDefault(Typeface.DEFAULT)
        } else Typeface.DEFAULT

        rootContainer = FrameLayout(this).apply { setBackgroundColor(Color.rgb(12, 16, 24)) }

        textureView = TextureView(this)
        textureView.surfaceTextureListener = object : TextureView.SurfaceTextureListener {
            override fun onSurfaceTextureAvailable(st: SurfaceTexture, width: Int, height: Int) {
                overlayView.updateVideoTransform()
                runCatching { decoderSurface?.release() }
                val surface = Surface(st)
                decoderSurface = surface
                surfaceReady = true
                startDecoder(surface)
            }
            override fun onSurfaceTextureSizeChanged(st: SurfaceTexture, width: Int, height: Int) {
                overlayView.updateVideoTransform()
            }
            override fun onSurfaceTextureDestroyed(st: SurfaceTexture): Boolean {
                // Rotation, backgrounding or a window recreation replaces the
                // surface. Stop decoding but keep the authenticated session so
                // the picture resumes on the next surface without reconnecting.
                surfaceReady = false
                stopDecoder()
                return true
            }
            override fun onSurfaceTextureUpdated(st: SurfaceTexture) {}
        }
        rootContainer.addView(
            textureView,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        )

        overlayView = RemoteOverlayView(this)
        rootContainer.addView(
            overlayView,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        )

        buildTopHud()
        if (allowControl) {
            buildBottomDock()
            buildCompactKeyboard()
            buildInlineTextBar()
        }

        rootContainer.setOnApplyWindowInsetsListener { _, insets ->
            if (Build.VERSION.SDK_INT >= 30) {
                val sys = insets.getInsets(WindowInsets.Type.displayCutout())
                val ime = insets.getInsets(WindowInsets.Type.ime())
                safeTopPx = sys.top
                safeBottomPx = sys.bottom
                safeLeftPx = sys.left
                safeRightPx = sys.right
                imeInsetPx = ime.bottom
            } else {
                @Suppress("DEPRECATION")
                run {
                    safeTopPx = insets.systemWindowInsetTop
                    safeBottomPx = insets.systemWindowInsetBottom
                    safeLeftPx = insets.systemWindowInsetLeft
                    safeRightPx = insets.systemWindowInsetRight
                }
            }
            applyHudSafeMargins()
            updateImeOverlayLayout()
            insets
        }

        setContentView(rootContainer)
        applyRemoteFullscreenBars()
        updateDockHighlight()
        updateZoomResetPill()
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) applyRemoteFullscreenBars()
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        rootContainer.post {
            applyHudSafeMargins()
            overlayView.updateVideoTransform()
            if (keyboardVisible) refreshKeyboard()
        }
    }

    private fun applyRemoteFullscreenBars() {
        if (Build.VERSION.SDK_INT >= 30) {
            window.insetsController?.let { controller ->
                controller.hide(WindowInsets.Type.statusBars() or WindowInsets.Type.navigationBars())
                controller.systemBarsBehavior = WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            }
        } else {
            @Suppress("DEPRECATION")
            window.decorView.systemUiVisibility = (
                View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                    or View.SYSTEM_UI_FLAG_FULLSCREEN
                    or View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                    or View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                    or View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                    or View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                )
        }
    }

    private fun hudChip(
        label: String,
        active: Boolean = false,
        danger: Boolean = false,
        onClick: () -> Unit
    ): TextView = TextView(this).apply {
        typeface = artFace
        text = label
        textSize = 12f
        gravity = Gravity.CENTER
        setTextColor(if (active || danger) Color.WHITE else inkColor)
        background = when {
            danger -> tintedPillBg(dangerColor, 14f)
            active -> tintedPillBg(accentColor, 14f)
            else -> glassBg(242, 14f, Color.argb(230, 210, 220, 235))
        }
        setPadding(dp(10f), dp(5f), dp(10f), dp(5f))
        setOnClickListener { onClick() }
    }

    private fun buildTopHud() {
        topHudBar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = glassBg(222, 22f)
            setPadding(dp(12f), dp(6f), dp(8f), dp(6f))
            elevation = dpF(8f)
        }
        val titlePrefix = if (remoteName.isNotBlank()) "$remoteName · " else ""
        statusView = TextView(this).apply {
            typeface = artFace
            setTextColor(inkColor)
            textSize = 12f
            maxLines = 1
            text = "${titlePrefix}正在同步画面…"
        }
        topHudBar.addView(statusView, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            marginEnd = dp(8f)
        })

        scaleToggleBtn = hudChip("完整显示") {
            fillRemote = !fillRemote
            scaleToggleBtn.text = if (fillRemote) "填充画面" else "完整显示"
            overlayView.resetViewport()
        }
        topHudBar.addView(scaleToggleBtn, LinearLayout.LayoutParams(-2, -2).apply { marginEnd = dp(5f) })

        zoomResetBtn = hudChip("1.0× 复位") {
            overlayView.resetViewport()
        }.apply { visibility = View.GONE }
        topHudBar.addView(zoomResetBtn, LinearLayout.LayoutParams(-2, -2).apply { marginEnd = dp(5f) })

        val hideBtn = hudChip("隐藏") { setHudCollapsed(true) }
        topHudBar.addView(hideBtn, LinearLayout.LayoutParams(-2, -2).apply { marginEnd = dp(5f) })

        val disconnectBtn = hudChip("断开", danger = true) { finish() }
        topHudBar.addView(disconnectBtn, LinearLayout.LayoutParams(-2, -2))

        val topScroll = HorizontalScrollView(this).apply {
            isHorizontalScrollBarEnabled = false
            addView(topHudBar)
        }
        topScroll.tag = "top_hud_scroll"
        rootContainer.addView(
            topScroll,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP or Gravity.CENTER_HORIZONTAL).apply {
                topMargin = dp(10f)
                leftMargin = dp(10f)
                rightMargin = dp(10f)
            }
        )

        hudExpandPill = TextView(this).apply {
            typeface = artFace
            text = "NM · 工具"
            textSize = 12.5f
            setTextColor(inkColor)
            background = glassBg(226, 18f)
            setPadding(dp(14f), dp(7f), dp(14f), dp(7f))
            elevation = dpF(8f)
            visibility = View.GONE
            setOnClickListener { setHudCollapsed(false) }
        }
        rootContainer.addView(
            hudExpandPill,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP or Gravity.START).apply {
                topMargin = dp(10f)
                leftMargin = dp(12f)
            }
        )
    }

    private fun buildBottomDock() {
        val dock = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = glassBg(228, 24f)
            setPadding(dp(10f), dp(7f), dp(10f), dp(7f))
            elevation = dpF(10f)
        }

        fun addDockItem(label: String, onClick: () -> Unit): TextView {
            val btn = hudChip(label, onClick = onClick)
            btn.setPadding(dp(12f), dp(7f), dp(12f), dp(7f))
            dock.addView(btn, LinearLayout.LayoutParams(-2, -2).apply { marginEnd = dp(6f) })
            return btn
        }

        keyboardDockBtn = addDockItem("键盘") { setKeyboardVisible(!keyboardVisible) }
        textDockBtn = addDockItem("文字") { setTextBarVisible(!textBarVisible) }
        mouseDockBtn = addDockItem("鼠标") {
            floatingMouseVisible = !floatingMouseVisible
            updateDockHighlight()
            overlayView.invalidate()
            if (!floatingMouseVisible) {
                showToast("已隐藏浮动鼠标，点击底部「鼠标」可重新显示")
            }
        }
        addDockItem("翻转") { toggleScreenOrientation() }
        addDockItem("退格") { sendScanTap(0x0e) }
        val enterBtn = hudChip("回车") { sendScanTap(0x1c) }.apply {
            setPadding(dp(12f), dp(7f), dp(12f), dp(7f))
        }
        dock.addView(enterBtn)

        bottomDock = dock
        val dockScroll = HorizontalScrollView(this).apply {
            isHorizontalScrollBarEnabled = false
            tag = "bottom_dock_scroll"
            addView(dock)
        }
        rootContainer.addView(
            dockScroll,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL).apply {
                bottomMargin = dp(12f)
                leftMargin = dp(10f)
                rightMargin = dp(10f)
            }
        )
    }

    private fun buildCompactKeyboard() {
        val panel = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = glassBg(236, 22f)
            setPadding(dp(6f), dp(8f), dp(6f), dp(8f))
            elevation = dpF(12f)
            visibility = View.GONE
        }
        keyboardPanel = panel
        rootContainer.addView(
            panel,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.BOTTOM).apply {
                leftMargin = dp(8f)
                rightMargin = dp(8f)
                bottomMargin = dp(8f)
            }
        )
        refreshKeyboard()
    }

    private fun buildInlineTextBar() {
        val bar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = glassBg(242, 20f)
            setPadding(dp(10f), dp(7f), dp(8f), dp(7f))
            elevation = dpF(14f)
            visibility = View.GONE
        }
        val input = EditText(this).apply {
            typeface = artFace
            setSingleLine(true)
            hint = "输入文字（支持中文，上方画面可拖动查看）…"
            textSize = 13.5f
            setTextColor(inkColor)
            setHintTextColor(Color.rgb(112, 126, 148))
            background = glassBg(252, 14f, Color.argb(190, 188, 201, 219))
            setPadding(dp(12f), dp(7f), dp(12f), dp(7f))
            imeOptions = EditorInfo.IME_ACTION_SEND or EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_FLAG_NO_FULLSCREEN
        }
        input.setOnEditorActionListener { _, actionId, _ ->
            if (actionId == EditorInfo.IME_ACTION_SEND || actionId == EditorInfo.IME_ACTION_DONE) {
                flushInlineText()
                true
            } else false
        }
        inlineInput = input
        bar.addView(input, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(6f) })

        val pasteBtn = hudChip("粘贴") {
            val clip = readClipboardText()
            if (clip.isNullOrEmpty()) {
                showToast("剪贴板为空")
            } else {
                NativeCore.text(clip)
                showToast("已发送剪贴板内容")
            }
        }
        bar.addView(pasteBtn, LinearLayout.LayoutParams(-2, -2).apply { marginEnd = dp(5f) })

        val sendBtn = hudChip("发送", active = true) { flushInlineText() }
        bar.addView(sendBtn, LinearLayout.LayoutParams(-2, -2).apply { marginEnd = dp(5f) })

        val switchKbBtn = hudChip("紧凑键盘") {
            setTextBarVisible(false)
            setKeyboardVisible(true)
        }
        bar.addView(switchKbBtn, LinearLayout.LayoutParams(-2, -2).apply { marginEnd = dp(5f) })

        val closeBtn = hudChip("收起") { setTextBarVisible(false) }
        bar.addView(closeBtn, LinearLayout.LayoutParams(-2, -2))

        inlineTextBar = bar
        rootContainer.addView(
            bar,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.BOTTOM).apply {
                leftMargin = dp(8f)
                rightMargin = dp(8f)
                bottomMargin = dp(8f)
            }
        )
    }

    private fun readClipboardText(): String? {
        val cm = getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager ?: return null
        val clip = cm.primaryClip ?: return null
        if (clip.itemCount <= 0) return null
        return clip.getItemAt(0).coerceToText(this)?.toString()
    }

    private fun flushInlineText() {
        val input = inlineInput ?: return
        val value = input.text?.toString().orEmpty()
        if (value.isNotEmpty()) {
            if (NativeCore.text(value)) {
                input.text.clear()
            }
        }
    }

    private fun setHudCollapsed(collapsed: Boolean) {
        hudCollapsed = collapsed
        val topScroll = rootContainer.findViewWithTag<View>("top_hud_scroll")
        val bottomScroll = rootContainer.findViewWithTag<View>("bottom_dock_scroll")
        topScroll?.visibility = if (collapsed) View.GONE else View.VISIBLE
        if (collapsed) {
            setKeyboardVisible(false)
            setTextBarVisible(false)
            bottomScroll?.visibility = View.GONE
        } else {
            bottomScroll?.visibility = if (keyboardVisible || textBarVisible) View.GONE else View.VISIBLE
        }
        hudExpandPill.visibility = if (collapsed) View.VISIBLE else View.GONE
    }

    private fun setKeyboardVisible(visible: Boolean) {
        keyboardVisible = visible
        if (visible) {
            if (textBarVisible) setTextBarVisible(false)
            hudCollapsed = false
            hudExpandPill.visibility = View.GONE
            rootContainer.findViewWithTag<View>("top_hud_scroll")?.visibility = View.VISIBLE
            refreshKeyboard()
        }
        keyboardPanel?.visibility = if (visible) View.VISIBLE else View.GONE
        rootContainer.findViewWithTag<View>("bottom_dock_scroll")?.visibility =
            if (visible || textBarVisible || hudCollapsed) View.GONE else View.VISIBLE
        updateDockHighlight()
        rootContainer.post { updateImeOverlayLayout() }
    }

    private fun setTextBarVisible(visible: Boolean) {
        textBarVisible = visible
        if (visible) {
            if (keyboardVisible) setKeyboardVisible(false)
            hudCollapsed = false
            hudExpandPill.visibility = View.GONE
            rootContainer.findViewWithTag<View>("top_hud_scroll")?.visibility = View.VISIBLE
        }
        inlineTextBar?.visibility = if (visible) View.VISIBLE else View.GONE
        rootContainer.findViewWithTag<View>("bottom_dock_scroll")?.visibility =
            if (visible || keyboardVisible || hudCollapsed) View.GONE else View.VISIBLE
        val imm = getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager
        if (visible) {
            inlineInput?.let { field ->
                field.requestFocus()
                field.post { imm?.showSoftInput(field, InputMethodManager.SHOW_IMPLICIT) }
            }
        } else {
            inlineInput?.let { field ->
                imm?.hideSoftInputFromWindow(field.windowToken, 0)
                field.clearFocus()
            }
            applyRemoteFullscreenBars()
        }
        updateDockHighlight()
        rootContainer.post { updateImeOverlayLayout() }
    }

    private fun updateDockHighlight() {
        fun styleBtn(btn: TextView?, active: Boolean) {
            btn ?: return
            btn.setTextColor(if (active) Color.WHITE else inkColor)
            btn.background = if (active) tintedPillBg(accentColor, 14f) else glassBg(242, 14f, Color.argb(230, 210, 220, 235))
        }
        styleBtn(mouseDockBtn, floatingMouseVisible)
        styleBtn(keyboardDockBtn, keyboardVisible)
        styleBtn(textDockBtn, textBarVisible)
    }

    private fun updateZoomResetPill() {
        val transformed = overlayView.isTransformed()
        zoomResetBtn.visibility = if (transformed) View.VISIBLE else View.GONE
        if (transformed) {
            zoomResetBtn.text = String.format("%.1f× 复位", overlayView.userZoom)
        }
    }

    private fun toggleScreenOrientation() {
        val isLandscape = resources.configuration.orientation == Configuration.ORIENTATION_LANDSCAPE
        requestedOrientation = if (isLandscape) {
            ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
        } else {
            ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
        }
    }

    private fun applyHudSafeMargins() {
        val topMargin = max(dp(10f), safeTopPx + dp(6f))
        val leftMargin = max(dp(10f), safeLeftPx + dp(6f))
        val rightMargin = max(dp(10f), safeRightPx + dp(6f))
        val bottomMargin = max(dp(10f), safeBottomPx + dp(6f))

        (rootContainer.findViewWithTag<View>("top_hud_scroll")?.layoutParams as? FrameLayout.LayoutParams)?.let {
            it.topMargin = topMargin
            it.leftMargin = leftMargin
            it.rightMargin = rightMargin
            rootContainer.findViewWithTag<View>("top_hud_scroll")?.layoutParams = it
        }
        (hudExpandPill.layoutParams as? FrameLayout.LayoutParams)?.let {
            it.topMargin = topMargin
            it.leftMargin = leftMargin
            hudExpandPill.layoutParams = it
        }
        (rootContainer.findViewWithTag<View>("bottom_dock_scroll")?.layoutParams as? FrameLayout.LayoutParams)?.let {
            it.bottomMargin = bottomMargin
            it.leftMargin = leftMargin
            it.rightMargin = rightMargin
            rootContainer.findViewWithTag<View>("bottom_dock_scroll")?.layoutParams = it
        }
        (keyboardPanel?.layoutParams as? FrameLayout.LayoutParams)?.let {
            it.bottomMargin = bottomMargin
            it.leftMargin = leftMargin
            it.rightMargin = rightMargin
            keyboardPanel?.layoutParams = it
        }
    }

    private fun updateImeOverlayLayout() {
        val bar = inlineTextBar
        if (bar != null && textBarVisible) {
            val lp = bar.layoutParams as FrameLayout.LayoutParams
            lp.bottomMargin = max(imeInsetPx, safeBottomPx) + dp(6f)
            lp.leftMargin = max(dp(8f), safeLeftPx + dp(4f))
            lp.rightMargin = max(dp(8f), safeRightPx + dp(4f))
            bar.layoutParams = lp
        }
        val overlayPx = when {
            textBarVisible -> max(imeInsetPx, safeBottomPx) + (inlineTextBar?.height ?: dp(56f)) + dp(10f)
            keyboardVisible -> (keyboardPanel?.height ?: dp(220f)) + safeBottomPx + dp(10f)
            else -> 0
        }
        overlayView.setImeOverlayHeight(overlayPx)
    }

    // ==================== Compact Virtual PC Keyboard ====================

    private fun refreshKeyboard() {
        val panel = keyboardPanel ?: return
        panel.removeAllViews()
        val compact = resources.configuration.orientation == Configuration.ORIENTATION_LANDSCAPE
        val keyH = dp(if (compact) 34f else 41f)
        val rowGap = dp(if (compact) 4f else 5f)

        fun makeRow(topGap: Int = rowGap): LinearLayout = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, keyH).apply {
                if (topGap > 0) topMargin = topGap
            }
        }

        fun addKey(
            row: LinearLayout,
            label: String,
            weight: Float = 1f,
            active: Boolean = false,
            primary: Boolean = false,
            onClick: () -> Unit
        ) {
            val key = TextView(this).apply {
                typeface = artFace
                text = label
                textSize = if (label.length >= 3) 11.5f else 13.5f
                gravity = Gravity.CENTER
                maxLines = 1
                setTextColor(if (active || primary) Color.WHITE else inkColor)
                background = when {
                    active -> tintedPillBg(accentColor, 10f)
                    primary -> tintedPillBg(emeraldColor, 10f)
                    else -> glassBg(246, 10f, Color.argb(210, 198, 210, 226))
                }
                setOnClickListener {
                    performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                    onClick()
                }
            }
            val lp = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, weight).apply {
                marginStart = dp(2f)
                marginEnd = dp(2f)
            }
            row.addView(key, lp)
        }

        if (!keyboardSymbols) {
            // Row 1: Numbers
            val rNum = makeRow(0)
            "1234567890".forEach { ch ->
                addKey(rNum, ch.toString()) { dispatchCharKey(ch) }
            }
            panel.addView(rNum)

            // Row 2: QWERTYUIOP
            val r1 = makeRow()
            "QWERTYUIOP".forEach { ch ->
                val shown = if (keyboardShift) ch.toString() else ch.lowercase()
                addKey(r1, shown) { dispatchCharKey(ch) }
            }
            panel.addView(r1)

            // Row 3: ASDFGHJKL
            val r2 = makeRow()
            "ASDFGHJKL".forEach { ch ->
                val shown = if (keyboardShift) ch.toString() else ch.lowercase()
                addKey(r2, shown) { dispatchCharKey(ch) }
            }
            panel.addView(r2)

            // Row 4: Shift + ZXCVBNM + Backspace
            val r3 = makeRow()
            addKey(r3, if (keyboardShift) "⇧开" else "⇧", weight = 1.45f, active = keyboardShift) {
                keyboardShift = !keyboardShift
                refreshKeyboard()
            }
            "ZXCVBNM".forEach { ch ->
                val shown = if (keyboardShift) ch.toString() else ch.lowercase()
                addKey(r3, shown) { dispatchCharKey(ch) }
            }
            addKey(r3, "⌫", weight = 1.45f) { sendScanTap(0x0e) }
            panel.addView(r3)

            // Row 5: 123, Ctrl, Alt, 文字, Space, Arrows, Enter, 收起
            val r4 = makeRow()
            addKey(r4, "123", weight = 1.2f) {
                keyboardSymbols = true
                refreshKeyboard()
            }
            addKey(r4, "Ctrl", weight = 1.15f, active = keyboardCtrl) {
                keyboardCtrl = !keyboardCtrl
                refreshKeyboard()
            }
            addKey(r4, "Alt", weight = 1.05f, active = keyboardAlt) {
                keyboardAlt = !keyboardAlt
                refreshKeyboard()
            }
            addKey(r4, "文字", weight = 1.15f) {
                setKeyboardVisible(false)
                setTextBarVisible(true)
            }
            addKey(r4, "空格", weight = 2.4f) { dispatchSpecialScan(0x39, false) }
            addKey(r4, "←", weight = 0.85f) { dispatchSpecialScan(0x4b, true) }
            addKey(r4, "↑", weight = 0.85f) { dispatchSpecialScan(0x48, true) }
            addKey(r4, "↓", weight = 0.85f) { dispatchSpecialScan(0x50, true) }
            addKey(r4, "→", weight = 0.85f) { dispatchSpecialScan(0x4d, true) }
            addKey(r4, "回车", weight = 1.3f, primary = true) { dispatchSpecialScan(0x1c, false) }
            addKey(r4, "收起", weight = 1.15f) { setKeyboardVisible(false) }
            panel.addView(r4)
        } else {
            // Symbol & PC Function Page
            val rFn = makeRow(0)
            addKey(rFn, "Esc") { dispatchSpecialScan(0x01, false) }
            addKey(rFn, "Tab") { dispatchSpecialScan(0x0f, false) }
            addKey(rFn, "Win") { dispatchSpecialScan(0x5b, true) }
            addKey(rFn, "F2") { dispatchSpecialScan(0x3c, false) }
            addKey(rFn, "F4") { dispatchSpecialScan(0x3e, false) }
            addKey(rFn, "F5") { dispatchSpecialScan(0x3f, false) }
            addKey(rFn, "F11") { dispatchSpecialScan(0x57, false) }
            addKey(rFn, "Del") { dispatchSpecialScan(0x53, true) }
            addKey(rFn, "Home") { dispatchSpecialScan(0x47, true) }
            addKey(rFn, "End") { dispatchSpecialScan(0x4f, true) }
            panel.addView(rFn)

            val rSym1 = makeRow()
            listOf("-", "/", ":", ";", "(", ")", "$", "&", "@", "\\").forEach { sym ->
                addKey(rSym1, sym) { NativeCore.text(sym) }
            }
            panel.addView(rSym1)

            val rSym2 = makeRow()
            listOf(".", ",", "?", "!", "'", "\"", "_", "[", "]").forEach { sym ->
                addKey(rSym2, sym) { NativeCore.text(sym) }
            }
            addKey(rSym2, "⌫", weight = 1.25f) { sendScanTap(0x0e) }
            panel.addView(rSym2)

            val rSym3 = makeRow()
            addKey(rSym3, "ABC", weight = 1.3f) {
                keyboardSymbols = false
                refreshKeyboard()
            }
            addKey(rSym3, "Ctrl", weight = 1.15f, active = keyboardCtrl) {
                keyboardCtrl = !keyboardCtrl
                refreshKeyboard()
            }
            addKey(rSym3, "Alt", weight = 1.05f, active = keyboardAlt) {
                keyboardAlt = !keyboardAlt
                refreshKeyboard()
            }
            addKey(rSym3, "复制", weight = 1.25f) { sendCtrlChord(0x2e) }
            addKey(rSym3, "粘贴", weight = 1.25f) { sendCtrlChord(0x2f) }
            addKey(rSym3, "全选", weight = 1.25f) { sendCtrlChord(0x1e) }
            addKey(rSym3, "撤销", weight = 1.25f) { sendCtrlChord(0x2c) }
            addKey(rSym3, "回车", weight = 1.35f, primary = true) { dispatchSpecialScan(0x1c, false) }
            addKey(rSym3, "收起", weight = 1.15f) { setKeyboardVisible(false) }
            panel.addView(rSym3)
        }
    }

    private fun scanCodeForAscii(ch: Char): Int = when (ch.uppercaseChar()) {
        '1' -> 0x02; '2' -> 0x03; '3' -> 0x04; '4' -> 0x05; '5' -> 0x06
        '6' -> 0x07; '7' -> 0x08; '8' -> 0x09; '9' -> 0x0a; '0' -> 0x0b
        'Q' -> 0x10; 'W' -> 0x11; 'E' -> 0x12; 'R' -> 0x13; 'T' -> 0x14
        'Y' -> 0x15; 'U' -> 0x16; 'I' -> 0x17; 'O' -> 0x18; 'P' -> 0x19
        'A' -> 0x1e; 'S' -> 0x1f; 'D' -> 0x20; 'F' -> 0x21; 'G' -> 0x22
        'H' -> 0x23; 'J' -> 0x24; 'K' -> 0x25; 'L' -> 0x26
        'Z' -> 0x2c; 'X' -> 0x2d; 'C' -> 0x2e; 'V' -> 0x2f; 'B' -> 0x30
        'N' -> 0x31; 'M' -> 0x32
        else -> 0
    }

    private fun sendScanTap(scan: Int, extended: Boolean = false) {
        NativeCore.key(scan, extended, true)
        NativeCore.key(scan, extended, false)
    }

    private fun sendCtrlChord(keyScan: Int) {
        NativeCore.key(0x1d, false, true)
        NativeCore.key(keyScan, false, true)
        NativeCore.key(keyScan, false, false)
        NativeCore.key(0x1d, false, false)
    }

    private fun dispatchSpecialScan(scan: Int, extended: Boolean) {
        val useCtrl = keyboardCtrl
        val useAlt = keyboardAlt
        val useShift = keyboardShift
        if (useCtrl) NativeCore.key(0x1d, false, true)
        if (useAlt) NativeCore.key(0x38, false, true)
        if (useShift) NativeCore.key(0x2a, false, true)
        NativeCore.key(scan, extended, true)
        NativeCore.key(scan, extended, false)
        if (useShift) NativeCore.key(0x2a, false, false)
        if (useAlt) NativeCore.key(0x38, false, false)
        if (useCtrl) NativeCore.key(0x1d, false, false)
        if (useCtrl || useAlt || useShift) {
            keyboardCtrl = false
            keyboardAlt = false
            keyboardShift = false
            refreshKeyboard()
        }
    }

    private fun dispatchCharKey(upperChar: Char) {
        if (keyboardCtrl || keyboardAlt) {
            val scan = scanCodeForAscii(upperChar)
            if (scan != 0) dispatchSpecialScan(scan, false)
            return
        }
        val out = if (keyboardShift) upperChar.toString() else upperChar.lowercase()
        NativeCore.text(out)
        if (keyboardShift) {
            keyboardShift = false
            refreshKeyboard()
        }
    }

    private fun showToast(message: String) {
        Toast.makeText(this, message, Toast.LENGTH_SHORT).show()
    }

    // ==================== Interactive Viewport + Floating Virtual Mouse ====================

    private inner class RemoteOverlayView(context: Context) : View(context) {
        var userZoom = 1f
            private set
        private var panX = 0f
        private var panY = 0f
        private var maxPanX = 0f
        private var maxPanY = 0f
        private var imeOverlayPx = 0
        private val fitRect = RectF()
        private val videoMatrix = Matrix()

        // Floating mouse geometry
        private val mousePanel = RectF()
        private val mouseShell = Path()
        private val seamPath = Path()
        private val wheelRect = RectF()
        private val movePillRect = RectF()
        private val closeBadgeRect = RectF()
        private val cursorArrow = Path()
        private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        private val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            typeface = artFace
            textAlign = Paint.Align.CENTER
        }

        // Gesture state
        private var multiGesture = false
        private var prevMidX = 0f
        private var prevMidY = 0f
        private var prevSpan = 0f
        private var twoFingerStartAt = 0L
        private var twoFingerMoved = false

        private var buttonGesture = false
        private var heldButton = 0 // 1 = left, 2 = right
        private var wheelGesture = false
        private var wheelDragged = false
        private var wheelAccumDy = 0f
        private var cursorMoveGesture = false
        private var viewportPanGesture = false
        private var directDragGesture = false
        private var canvasGesture = false
        private var canvasDragged = false

        private var downTouchX = 0f
        private var downTouchY = 0f
        private var lastTouchX = 0f
        private var lastTouchY = 0f
        private var lastMoveSendMs = 0L

        init {
            contentDescription = "远程画面，双指缩放画面，放大后单指拖动画面可平移查看内容；浮动鼠标支持左键、右键、滚轮与底部移动手柄"
        }

        private fun visibleHeightPx(): Float = (height - imeOverlayPx).coerceAtLeast(dp(140f)).toFloat()

        private fun effectiveBaseScale(): Float {
            if (width <= 0 || height <= 0 || videoWidth <= 0 || videoHeight <= 0) return 1f
            val sx = width.toFloat() / videoWidth
            val sy = height.toFloat() / videoHeight
            return if (fillRemote) max(sx, sy) else min(sx, sy)
        }

        fun isTransformed(): Boolean = userZoom > 1.02f || abs(panX) > 2f || abs(panY) > 2f

        fun canPan(): Boolean = maxPanX > 2f || maxPanY > 2f

        fun resetViewport() {
            userZoom = 1f
            panX = 0f
            panY = 0f
            updateVideoTransform()
            updateZoomResetPill()
        }

        fun setImeOverlayHeight(px: Int) {
            if (imeOverlayPx == px) return
            imeOverlayPx = px
            updateVideoTransform()
            if (px > 0) focusCursorInVisibleBand()
            invalidate()
        }

        fun updateVideoTransform() {
            if (width <= 0 || height <= 0 || videoWidth <= 0 || videoHeight <= 0) return
            val scale = effectiveBaseScale() * userZoom
            val drawnW = videoWidth * scale
            val drawnH = videoHeight * scale

            maxPanX = max(0f, (drawnW - width) / 2f)
            val visH = visibleHeightPx()
            val extraBottomPan = if (imeOverlayPx > 0) imeOverlayPx.toFloat() else 0f
            maxPanY = max(0f, (drawnH - visH) / 2f) + extraBottomPan / 2f

            panX = panX.coerceIn(-maxPanX, maxPanX)
            val minPanY = -max(0f, (drawnH - height) / 2f) - extraBottomPan
            val maxPositivePanY = max(0f, (drawnH - height) / 2f)
            panY = panY.coerceIn(minPanY, maxPositivePanY)

            val left = (width - drawnW) / 2f + panX
            val top = (height - drawnH) / 2f + panY
            fitRect.set(left, top, left + drawnW, top + drawnH)

            videoMatrix.reset()
            videoMatrix.postScale(drawnW / width.toFloat(), drawnH / height.toFloat())
            videoMatrix.postTranslate(left, top)
            textureView.setTransform(videoMatrix)
            invalidate()
        }

        private fun screenToRemote(sx: Float, sy: Float): Pair<Int, Int> {
            val w = fitRect.width().coerceAtLeast(1f)
            val h = fitRect.height().coerceAtLeast(1f)
            val nx = (((sx - fitRect.left) / w).coerceIn(0f, 1f) * 65535f).roundToInt()
            val ny = (((sy - fitRect.top) / h).coerceIn(0f, 1f) * 65535f).roundToInt()
            return Pair(nx, ny)
        }

        private fun remoteToScreenX(rx: Int): Float = fitRect.left + fitRect.width() * (rx / 65535f)
        private fun remoteToScreenY(ry: Int): Float = fitRect.top + fitRect.height() * (ry / 65535f)

        private fun focusCursorInVisibleBand() {
            val visH = visibleHeightPx()
            val cy = remoteToScreenY(cursorY)
            val safeTop = safeTopPx + dpF(56f)
            val safeBottom = visH - dpF(26f)
            if (cy > safeBottom) {
                panY -= (cy - safeBottom)
                updateVideoTransform()
            } else if (cy < safeTop) {
                panY += (safeTop - cy)
                updateVideoTransform()
            }
        }

        private fun keepCursorInVisibleViewport() {
            if (!canPan()) return
            val cx = remoteToScreenX(cursorX)
            val cy = remoteToScreenY(cursorY)
            val marginX = dpF(36f)
            val marginTop = safeTopPx + dpF(52f)
            val marginBottom = visibleHeightPx() - dpF(36f)
            var changed = false
            if (cx < marginX) { panX += (marginX - cx); changed = true }
            else if (cx > width - marginX) { panX -= (cx - (width - marginX)); changed = true }
            if (cy < marginTop) { panY += (marginTop - cy); changed = true }
            else if (cy > marginBottom) { panY -= (cy - marginBottom); changed = true }
            if (changed) updateVideoTransform()
        }

        private fun computeMouseGeometry() {
            val cx = remoteToScreenX(cursorX)
            val cy = remoteToScreenY(cursorY)
            val visH = visibleHeightPx()
            val pad = dpF(8f)
            val mouseW = min(dpF(64f), max(dpF(52f), width - pad * 2f))
            val mouseH = min(dpF(88f), max(dpF(72f), visH - pad * 2f))

            var left = cx + dpF(14f)
            var flippedLeft = false
            if (left + mouseW + dpF(12f) > width - pad) {
                left = cx - dpF(14f) - mouseW
                flippedLeft = true
            }
            var top = cy + dpF(10f)
            if (top + mouseH > visH - pad) {
                top = cy - mouseH - dpF(8f)
            }
            left = left.coerceIn(pad, (width - pad - mouseW).coerceAtLeast(pad))
            top = top.coerceIn(safeTopPx + pad, (visH - pad - mouseH).coerceAtLeast(safeTopPx + pad))
            mousePanel.set(left, top, left + mouseW, top + mouseH)

            // Ergonomic rounded mouse shell path
            val topR = mouseW * 0.44f
            val botR = mouseW * 0.48f
            mouseShell.reset()
            mouseShell.addRoundRect(
                mousePanel,
                floatArrayOf(topR, topR, topR, topR, botR, botR, botR, botR),
                Path.Direction.CW
            )

            // Wheel capsule in center of top buttons
            val splitY = top + mouseH * 0.52f
            val wheelW = dpF(13f)
            val wheelH = dpF(26f)
            wheelRect.set(
                mousePanel.centerX() - wheelW / 2f,
                top + dpF(10f),
                mousePanel.centerX() + wheelW / 2f,
                top + dpF(10f) + wheelH
            )

            // Seam lines dividing left/right buttons and bottom move palm
            seamPath.reset()
            seamPath.moveTo(mousePanel.centerX(), top + dpF(2f))
            seamPath.lineTo(mousePanel.centerX(), splitY)
            seamPath.moveTo(left + dpF(3f), splitY)
            seamPath.lineTo(mousePanel.right - dpF(3f), splitY)

            // Bottom move handle pill
            movePillRect.set(
                left + dpF(8f),
                splitY + dpF(7f),
                mousePanel.right - dpF(8f),
                mousePanel.bottom - dpF(8f)
            )

            // Close badge on outer top corner
            val badgeR = dpF(11f)
            val badgeCx = if (flippedLeft) left - dpF(2f) else mousePanel.right + dpF(2f)
            val badgeCy = top + dpF(2f)
            closeBadgeRect.set(badgeCx - badgeR, badgeCy - badgeR, badgeCx + badgeR, badgeCy + badgeR)

            // Cursor arrow tip at exact (cx, cy)
            val s = dpF(1f)
            cursorArrow.reset()
            cursorArrow.moveTo(cx, cy)
            cursorArrow.lineTo(cx, cy + 17f * s)
            cursorArrow.lineTo(cx + 4.4f * s, cy + 13.2f * s)
            cursorArrow.lineTo(cx + 7.4f * s, cy + 19.5f * s)
            cursorArrow.lineTo(cx + 10.2f * s, cy + 18.1f * s)
            cursorArrow.lineTo(cx + 7.2f * s, cy + 12.1f * s)
            cursorArrow.lineTo(cx + 12.6f * s, cy + 12.1f * s)
            cursorArrow.close()
        }

        override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
            super.onSizeChanged(w, h, oldw, oldh)
            updateVideoTransform()
        }

        override fun onDraw(canvas: Canvas) {
            super.onDraw(canvas)
            if (!allowControl || !floatingMouseVisible || fitRect.width() < 2f) return
            computeMouseGeometry()

            val left = mousePanel.left
            val top = mousePanel.top
            val right = mousePanel.right
            val bottom = mousePanel.bottom
            val midX = mousePanel.centerX()
            val splitY = top + mousePanel.height() * 0.52f

            // 1. Soft diffused drop shadow
            canvas.save()
            canvas.translate(0f, dpF(3f))
            paint.style = Paint.Style.FILL
            paint.shader = null
            paint.color = Color.argb(64, 14, 24, 46)
            canvas.drawPath(mouseShell, paint)
            canvas.restore()

            // 2. Translucent iOS Frosted White Liquid Glass Mouse Body
            paint.style = Paint.Style.FILL
            paint.shader = LinearGradient(
                left, top, right, bottom,
                Color.argb(236, 255, 255, 255),
                Color.argb(218, 228, 238, 250),
                Shader.TileMode.CLAMP
            )
            canvas.drawPath(mouseShell, paint)
            paint.shader = null

            // 3. Active press highlights clipped to mouse shell
            canvas.save()
            canvas.clipPath(mouseShell)
            if (buttonGesture && heldButton == 1) {
                paint.color = Color.argb(180, 200, 244, 224)
                canvas.drawRect(left, top, midX, splitY, paint)
            } else if (buttonGesture && heldButton == 2) {
                paint.color = Color.argb(180, 204, 228, 255)
                canvas.drawRect(midX, top, right, splitY, paint)
            } else if (cursorMoveGesture) {
                paint.color = Color.argb(165, 214, 236, 255)
                canvas.drawRect(left, splitY, right, bottom, paint)
            }
            canvas.restore()

            // 4. Specular border + seam lines
            paint.style = Paint.Style.STROKE
            paint.strokeWidth = dpF(1.3f)
            paint.color = Color.argb(245, 255, 255, 255)
            canvas.drawPath(mouseShell, paint)

            paint.strokeWidth = dpF(1f)
            paint.color = Color.argb(56, 20, 28, 43)
            canvas.drawPath(seamPath, paint)

            // 5. Scroll wheel capsule
            paint.style = Paint.Style.FILL
            paint.color = if (wheelGesture) accentColor else Color.argb(225, 240, 245, 252)
            val wr = wheelRect.width() / 2f
            canvas.drawRoundRect(wheelRect, wr, wr, paint)
            paint.style = Paint.Style.STROKE
            paint.strokeWidth = dpF(1f)
            paint.color = if (wheelGesture) Color.WHITE else Color.argb(120, 75, 89, 110)
            canvas.drawRoundRect(wheelRect, wr, wr, paint)

            // Wheel notches
            val notchColor = if (wheelGesture) Color.WHITE else Color.argb(135, 75, 89, 110)
            paint.color = notchColor
            for (i in -1..1) {
                val ny = wheelRect.centerY() + i * dpF(4f)
                canvas.drawLine(wheelRect.left + dpF(3f), ny, wheelRect.right - dpF(3f), ny, paint)
            }

            // 6. Labels: 左 / 右 / 移动
            textPaint.textSize = dpF(11f)
            textPaint.color = if (buttonGesture && heldButton == 1) emeraldColor else inkColor
            canvas.drawText("左", (left + wheelRect.left) / 2f, top + (splitY - top) * 0.62f, textPaint)

            textPaint.color = if (buttonGesture && heldButton == 2) accentColor else inkColor
            canvas.drawText("右", (wheelRect.right + right) / 2f, top + (splitY - top) * 0.62f, textPaint)

            // Move handle pill
            paint.style = Paint.Style.FILL
            paint.color = if (cursorMoveGesture) Color.argb(235, 10, 122, 255) else Color.argb(175, 232, 240, 252)
            val pr = movePillRect.height() / 2f
            canvas.drawRoundRect(movePillRect, pr, pr, paint)
            textPaint.textSize = dpF(10.5f)
            textPaint.color = if (cursorMoveGesture) Color.WHITE else mutedColor
            val baseline = movePillRect.centerY() - (textPaint.descent() + textPaint.ascent()) / 2f
            canvas.drawText("移动", movePillRect.centerX(), baseline, textPaint)

            // 7. Close × badge
            paint.style = Paint.Style.FILL
            paint.color = Color.argb(235, 255, 255, 255)
            canvas.drawOval(closeBadgeRect, paint)
            paint.style = Paint.Style.STROKE
            paint.strokeWidth = dpF(1f)
            paint.color = Color.argb(110, 75, 89, 110)
            canvas.drawOval(closeBadgeRect, paint)
            textPaint.textSize = dpF(11.5f)
            textPaint.color = mutedColor
            val closeBase = closeBadgeRect.centerY() - (textPaint.descent() + textPaint.ascent()) / 2f
            canvas.drawText("×", closeBadgeRect.centerX(), closeBase, textPaint)

            // 8. Remote Cursor Pointer Arrow
            paint.style = Paint.Style.FILL
            paint.color = Color.WHITE
            canvas.drawPath(cursorArrow, paint)
            paint.style = Paint.Style.STROKE
            paint.strokeWidth = dpF(1.4f)
            paint.color = inkColor
            canvas.drawPath(cursorArrow, paint)
        }

        private fun releaseHeldButton() {
            if (heldButton == 1) NativeCore.mouse(cursorX, cursorY, 2)
            else if (heldButton == 2) NativeCore.mouse(cursorX, cursorY, 4)
            heldButton = 0
            buttonGesture = false
        }

        override fun onTouchEvent(event: MotionEvent): Boolean {
            val touchSlop = dpF(7f)
            when (event.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    val x = event.x
                    val y = event.y
                    downTouchX = x; downTouchY = y
                    lastTouchX = x; lastTouchY = y
                    multiGesture = false
                    buttonGesture = false
                    wheelGesture = false
                    wheelDragged = false
                    wheelAccumDy = 0f
                    cursorMoveGesture = false
                    viewportPanGesture = false
                    directDragGesture = false
                    canvasGesture = false
                    canvasDragged = false

                    if (allowControl && floatingMouseVisible) {
                        computeMouseGeometry()
                        val closeHit = RectF(closeBadgeRect).apply { inset(-dpF(5f), -dpF(5f)) }
                        if (closeHit.contains(x, y)) {
                            floatingMouseVisible = false
                            updateDockHighlight()
                            invalidate()
                            showToast("已隐藏浮动鼠标，点击底部「鼠标」可重新显示")
                            return true
                        }
                        val wheelHit = RectF(wheelRect).apply { inset(-dpF(5f), -dpF(4f)) }
                        if (wheelHit.contains(x, y)) {
                            wheelGesture = true
                            invalidate()
                            return true
                        }
                        if (mousePanel.contains(x, y)) {
                            val splitY = mousePanel.top + mousePanel.height() * 0.52f
                            if (y >= splitY) {
                                cursorMoveGesture = true
                            } else if (x < mousePanel.centerX()) {
                                buttonGesture = true
                                heldButton = 1
                                NativeCore.mouse(cursorX, cursorY, 1)
                            } else {
                                buttonGesture = true
                                heldButton = 2
                                NativeCore.mouse(cursorX, cursorY, 3)
                            }
                            invalidate()
                            return true
                        }
                    }

                    canvasGesture = true
                    return true
                }

                MotionEvent.ACTION_POINTER_DOWN -> {
                    if (event.pointerCount == 2) {
                        if (buttonGesture) releaseHeldButton()
                        if (directDragGesture) {
                            NativeCore.mouse(cursorX, cursorY, 2)
                            directDragGesture = false
                        }
                        wheelGesture = false
                        cursorMoveGesture = false
                        viewportPanGesture = false
                        canvasGesture = false
                        multiGesture = true
                        twoFingerStartAt = event.eventTime
                        twoFingerMoved = false
                        prevMidX = (event.getX(0) + event.getX(1)) / 2f
                        prevMidY = (event.getY(0) + event.getY(1)) / 2f
                        prevSpan = hypot(event.getX(0) - event.getX(1), event.getY(0) - event.getY(1)).coerceAtLeast(1f)
                        invalidate()
                    }
                    return true
                }

                MotionEvent.ACTION_MOVE -> {
                    if (multiGesture && event.pointerCount >= 2) {
                        val midX = (event.getX(0) + event.getX(1)) / 2f
                        val midY = (event.getY(0) + event.getY(1)) / 2f
                        val span = hypot(event.getX(0) - event.getX(1), event.getY(0) - event.getY(1)).coerceAtLeast(1f)
                        val dMidX = midX - prevMidX
                        val dMidY = midY - prevMidY
                        if (abs(span - prevSpan) > dpF(5f) || hypot(dMidX, dMidY) > dpF(6f)) {
                            twoFingerMoved = true
                        }
                        val zoomFactor = span / prevSpan
                        val oldZoom = userZoom
                        val newZoom = (oldZoom * zoomFactor).coerceIn(1f, 4f)
                        val ratio = newZoom / oldZoom
                        val centerX = width / 2f
                        val centerY = height / 2f
                        panX = (panX - (midX - centerX)) * ratio + (midX - centerX) + dMidX
                        panY = (panY - (midY - centerY)) * ratio + (midY - centerY) + dMidY
                        userZoom = newZoom
                        prevMidX = midX
                        prevMidY = midY
                        prevSpan = span
                        updateVideoTransform()
                        updateZoomResetPill()
                        return true
                    }

                    val x = event.x
                    val y = event.y
                    val dx = x - lastTouchX
                    val dy = y - lastTouchY
                    lastTouchX = x
                    lastTouchY = y

                    if (wheelGesture) {
                        if (abs(y - downTouchY) > dpF(4f)) wheelDragged = true
                        wheelAccumDy += dy
                        val stepPx = dpF(16f)
                        while (abs(wheelAccumDy) >= stepPx) {
                            val dir = if (wheelAccumDy > 0) -1 else 1
                            wheelAccumDy -= (if (wheelAccumDy > 0) stepPx else -stepPx)
                            NativeCore.wheel(cursorX, cursorY, dir * 120)
                        }
                        return true
                    }

                    if (cursorMoveGesture || (buttonGesture && heldButton != 0)) {
                        val w = fitRect.width().coerceAtLeast(1f)
                        val h = fitRect.height().coerceAtLeast(1f)
                        val gain = if (cursorMoveGesture) 1.15f else 1.0f
                        cursorX = (cursorX + (dx * gain / w * 65535f).roundToInt()).coerceIn(0, 65535)
                        cursorY = (cursorY + (dy * gain / h * 65535f).roundToInt()).coerceIn(0, 65535)
                        if (event.eventTime - lastMoveSendMs >= 10L) {
                            NativeCore.mouse(cursorX, cursorY, 0)
                            lastMoveSendMs = event.eventTime
                        }
                        keepCursorInVisibleViewport()
                        invalidate()
                        return true
                    }

                    if (canvasGesture) {
                        if (!canvasDragged && hypot(x - downTouchX, y - downTouchY) > touchSlop) {
                            canvasDragged = true
                            if (canPan() || !allowControl || floatingMouseVisible) {
                                viewportPanGesture = true
                            } else {
                                directDragGesture = true
                                val (rx, ry) = screenToRemote(downTouchX, downTouchY)
                                cursorX = rx; cursorY = ry
                                NativeCore.mouse(cursorX, cursorY, 1)
                            }
                        }
                        if (viewportPanGesture) {
                            panX += dx
                            panY += dy
                            updateVideoTransform()
                            updateZoomResetPill()
                        } else if (directDragGesture) {
                            val (rx, ry) = screenToRemote(x, y)
                            cursorX = rx; cursorY = ry
                            if (event.eventTime - lastMoveSendMs >= 12L) {
                                NativeCore.mouse(cursorX, cursorY, 0)
                                lastMoveSendMs = event.eventTime
                            }
                        }
                        return true
                    }
                    return true
                }

                MotionEvent.ACTION_POINTER_UP -> {
                    if (multiGesture && event.pointerCount == 2) {
                        if (allowControl && !twoFingerMoved && event.eventTime - twoFingerStartAt < 280L) {
                            val (rx, ry) = screenToRemote(prevMidX, prevMidY)
                            cursorX = rx; cursorY = ry
                            NativeCore.mouse(cursorX, cursorY, 3)
                            NativeCore.mouse(cursorX, cursorY, 4)
                            performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
                            invalidate()
                        }
                        multiGesture = false
                    }
                    return true
                }

                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                    val cancelled = event.actionMasked == MotionEvent.ACTION_CANCEL
                    if (wheelGesture) {
                        if (!cancelled && !wheelDragged) {
                            NativeCore.mouse(cursorX, cursorY, 5)
                            NativeCore.mouse(cursorX, cursorY, 6)
                        }
                        wheelGesture = false
                        wheelDragged = false
                        invalidate()
                    }
                    if (buttonGesture) {
                        releaseHeldButton()
                        invalidate()
                    }
                    if (cursorMoveGesture) {
                        NativeCore.mouse(cursorX, cursorY, 0)
                        cursorMoveGesture = false
                        invalidate()
                    }
                    if (directDragGesture) {
                        NativeCore.mouse(cursorX, cursorY, 2)
                        directDragGesture = false
                    }
                    if (canvasGesture && !canvasDragged && !cancelled && allowControl) {
                        val (rx, ry) = screenToRemote(event.x, event.y)
                        cursorX = rx; cursorY = ry
                        NativeCore.mouse(cursorX, cursorY, 1)
                        NativeCore.mouse(cursorX, cursorY, 2)
                        invalidate()
                    }
                    viewportPanGesture = false
                    canvasGesture = false
                    canvasDragged = false
                    multiGesture = false
                    if (!cancelled) performClick()
                    return true
                }
            }
            return super.onTouchEvent(event)
        }

        override fun performClick(): Boolean = super.performClick()
    }

    // ==================== H.264 Hardware Video Decoder Loop ====================

    @Synchronized
    private fun startDecoder(surface: Surface) {
        stopDecoder()
        running.set(true)
        // A fresh decoder can only start from a keyframe.
        runCatching { NativeCore.requestKeyframe() }
        worker = Thread({ decode(surface) }, "nm-video-decoder").also { it.start() }
    }

    @Synchronized
    private fun stopDecoder() {
        running.set(false)
        val current = worker
        worker = null
        if (current != null && current !== Thread.currentThread() && current.isAlive) {
            runCatching { current.join(600) }
        }
    }

    private fun closeSession() {
        if (!sessionClosed.compareAndSet(false, true)) return
        runCatching { NativeCore.closeView() }
        Network.viewerClosed()
    }

    private fun createDecoder(surface: Surface, lowLatency: Boolean): MediaCodec {
        val codec = MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
        try {
            val format = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, videoWidth, videoHeight)
            if (Build.VERSION.SDK_INT >= 30 && lowLatency) {
                format.setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
            }
            codec.configure(format, surface, null, 0)
            codec.start()
            return codec
        } catch (e: Exception) {
            codec.release()
            throw e
        }
    }

    private fun drainOutput(codec: MediaCodec, info: MediaCodec.BufferInfo): Int {
        var count = 0
        while (true) {
            val outIndex = codec.dequeueOutputBuffer(info, 0)
            if (outIndex < 0) break
            codec.releaseOutputBuffer(outIndex, true)
            count++
        }
        return count
    }

    private fun decode(surface: Surface) {
        var codec: MediaCodec? = null
        val prefix = if (remoteName.isNotBlank()) "$remoteName · " else ""
        var sessionEnded = false
        try {
            var active = try { createDecoder(surface, true) } catch (_: Exception) { createDecoder(surface, false) }
            codec = active
            val info = MediaCodec.BufferInfo()
            var displayed = 0
            var fed = 0
            var starved = 0
            var last = SystemClock.elapsedRealtime()
            while (running.get()) {
                displayed += drainOutput(active, info)
                val packet = try {
                    NativeCore.nextFrame()
                } catch (_: IllegalStateException) {
                    var restored = false
                    for ((attempt, delay) in listOf(1000L, 2000L, 4000L).withIndex()) {
                        if (!running.get()) break
                        runOnUiThread { statusView.text = "${prefix}连接中断，正在重连（${attempt + 1}/3）…" }
                        Thread.sleep(delay)
                        if (!running.get()) break
                        val result = NativeCore.reconnectView()
                        if (result.startsWith("ok:")) {
                            restored = true
                            break
                        }
                    }
                    if (!running.get()) break
                    if (!restored) error("重连失败")
                    active.flush()
                    displayed = 0
                    fed = 0
                    starved = 0
                    last = SystemClock.elapsedRealtime()
                    continue
                }
                if (packet != null && packet.size > 9) {
                    val pts = ByteBuffer.wrap(packet, 0, 8).order(ByteOrder.BIG_ENDIAN).long
                    val isKey = packet[8].toInt() != 0
                    var index = active.dequeueInputBuffer(8_000)
                    if (index < 0) {
                        displayed += drainOutput(active, info)
                        index = active.dequeueInputBuffer(8_000)
                    }
                    if (index >= 0) {
                        val buffer = active.getInputBuffer(index) ?: error("无法访问解码缓冲区")
                        buffer.clear()
                        val payloadLen = packet.size - 9
                        if (payloadLen <= buffer.remaining()) {
                            buffer.put(packet, 9, payloadLen)
                            val flags = if (isKey) MediaCodec.BUFFER_FLAG_KEY_FRAME else 0
                            active.queueInputBuffer(index, 0, payloadLen, pts, flags)
                            fed++
                        } else {
                            active.queueInputBuffer(index, 0, 0, pts, 0)
                            NativeCore.requestKeyframe()
                        }
                    } else {
                        NativeCore.requestKeyframe()
                    }
                }
                displayed += drainOutput(active, info)
                val now = SystemClock.elapsedRealtime()
                if (now - last >= 1000) {
                    val fps = displayed * 1000.0 / (now - last)
                    val path = runCatching { NativeCore.pathInfo() }
                        .getOrNull()?.takeIf { it.startsWith("ok:") }?.removePrefix("ok:") ?: "正在选择线路"
                    // Frames went in but nothing came out: ask for a keyframe and,
                    // if the decoder stays silent, rebuild it instead of showing 0 fps.
                    val recovering = fed > 0 && displayed == 0
                    if (recovering) {
                        starved++
                        runCatching { NativeCore.requestKeyframe() }
                        if (starved >= 3) {
                            runCatching { active.stop() }
                            runCatching { active.release() }
                            active = try { createDecoder(surface, true) } catch (_: Exception) { createDecoder(surface, false) }
                            codec = active
                            runCatching { NativeCore.requestKeyframe() }
                            starved = 0
                        }
                    } else {
                        starved = 0
                    }
                    val suffix = if (recovering) " · 正在重新同步画面" else ""
                    runOnUiThread {
                        statusView.text = "$prefix${videoWidth}×${videoHeight} · ${"%.1f".format(fps)} fps · $path$suffix"
                    }
                    displayed = 0
                    fed = 0
                    last = now
                }
            }
        } catch (_: Exception) {
            sessionEnded = true
            runOnUiThread { statusView.text = "${prefix}远程会话已断开" }
        } finally {
            running.set(false)
            runCatching { codec?.stop() }
            runCatching { codec?.release() }
            // A replaced surface only pauses decoding; the session itself ends
            // with the activity or with an unrecoverable stream error.
            if (sessionEnded) closeSession()
        }
    }

    override fun onDestroy() {
        surfaceReady = false
        stopDecoder()
        closeSession()
        runCatching { decoderSurface?.release() }
        decoderSurface = null
        super.onDestroy()
    }
}
