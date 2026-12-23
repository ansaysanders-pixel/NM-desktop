package com.nmdesktop.app

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.GestureDescription
import android.graphics.Path
import android.graphics.Point
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.KeyEvent
import android.view.WindowManager
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.lang.ref.WeakReference

class ControlService : AccessibilityService() {
    companion object {
        private val mutableConnected = MutableStateFlow(false)
        val connected = mutableConnected.asStateFlow()
        @Volatile private var instance = WeakReference<ControlService>(null)
        fun resetActive() { instance.get()?.let { service -> service.handler.post { service.resetGesture() } } }
    }
    private val handler = Handler(Looper.getMainLooper())
    private var stroke: GestureDescription.StrokeDescription? = null
    private var inflight = false
    private var pressed = false
    private var ending = false
    private var lastX = 0f
    private var lastY = 0f
    private var pendingX = 0f
    private var pendingY = 0f
    private var rightX = 0f
    private var rightY = 0f
    private var modifiers = 0
    private val heldKeys = mutableSetOf<Int>()

    override fun onServiceConnected() {
        super.onServiceConnected()
        instance = WeakReference(this)
        mutableConnected.value = true
        Network.applySavedControlState()
        handler.post(poll)
    }
    override fun onAccessibilityEvent(event: AccessibilityEvent?) { }
    override fun onInterrupt() { resetGesture() }

    private val poll = object : Runnable {
        override fun run() {
            if (!mutableConnected.value) return
            if (Network.status.value.running) {
                for (index in 0 until 32) {
                    val message = runCatching { NativeCore.pollControl() }.getOrNull() ?: break
                    try { handle(message) } finally { message.fill(0) }
                }
            }
            handler.postDelayed(this, 8)
        }
    }

    @Suppress("DEPRECATION")
    private fun point(x: Int, y: Int): Pair<Float, Float> {
        val size = Point()
        getSystemService(WindowManager::class.java).defaultDisplay.getRealSize(size)
        return Pair(x.toFloat() / 65535f * (size.x - 1).coerceAtLeast(1), y.toFloat() / 65535f * (size.y - 1).coerceAtLeast(1))
    }

    private fun handle(message: ByteArray) {
        if (message.size < 4) return
        val tag = String(message, 0, 4, Charsets.US_ASCII)
        if (tag == "RSET") { resetGesture(); return }
        if (!Network.status.value.allowControl) return
        when (tag) {
            "MABS" -> if (message.size == 9) {
                val x = (message[4].toInt() and 255) * 256 + (message[5].toInt() and 255)
                val y = (message[6].toInt() and 255) * 256 + (message[7].toInt() and 255)
                val (px, py) = point(x, y)
                when (message[8].toInt()) {
                    1 -> begin(px, py)
                    0 -> move(px, py)
                    2 -> end(px, py)
                    3 -> { rightX = px; rightY = py }
                    4 -> longPress(rightX, rightY)
                }
            }
            "MWHL" -> if (message.size == 10) {
                val x = (message[4].toInt() and 255) * 256 + (message[5].toInt() and 255)
                val y = (message[6].toInt() and 255) * 256 + (message[7].toInt() and 255)
                val delta = ((message[8].toInt() shl 8) or (message[9].toInt() and 255)).toShort().toInt()
                val (px, py) = point(x, y)
                scrollWheel(px, py, delta)
            }
            "KEYS" -> if (message.size == 7) {
                val scan = (message[4].toInt() and 255) * 256 + (message[5].toInt() and 255)
                val flags = message[6].toInt()
                key(scan, flags and 1 != 0, flags and 2 != 0)
            }
            "TEXT" -> if (message.size >= 7) {
                val length = (message[4].toInt() and 255) * 256 + (message[5].toInt() and 255)
                if (length == message.size - 6) commit(String(message, 6, length, Charsets.UTF_8))
            }
        }
    }

    private fun key(scan: Int, extended: Boolean, down: Boolean) {
        val code = if (extended) when (scan) {
            0x1c -> KeyEvent.KEYCODE_NUMPAD_ENTER
            0x1d -> KeyEvent.KEYCODE_CTRL_RIGHT
            0x38 -> KeyEvent.KEYCODE_ALT_RIGHT
            0x47 -> KeyEvent.KEYCODE_MOVE_HOME
            0x48 -> KeyEvent.KEYCODE_DPAD_UP
            0x49 -> KeyEvent.KEYCODE_PAGE_UP
            0x4b -> KeyEvent.KEYCODE_DPAD_LEFT
            0x4d -> KeyEvent.KEYCODE_DPAD_RIGHT
            0x4f -> KeyEvent.KEYCODE_MOVE_END
            0x50 -> KeyEvent.KEYCODE_DPAD_DOWN
            0x51 -> KeyEvent.KEYCODE_PAGE_DOWN
            0x53 -> KeyEvent.KEYCODE_FORWARD_DEL
            0x5b, 0x5c -> {
                if (down) performGlobalAction(GLOBAL_ACTION_HOME)
                return
            }
            else -> 0
        } else when (scan) {
            0x01 -> KeyEvent.KEYCODE_ESCAPE
            0x02 -> KeyEvent.KEYCODE_1; 0x03 -> KeyEvent.KEYCODE_2; 0x04 -> KeyEvent.KEYCODE_3
            0x05 -> KeyEvent.KEYCODE_4; 0x06 -> KeyEvent.KEYCODE_5; 0x07 -> KeyEvent.KEYCODE_6
            0x08 -> KeyEvent.KEYCODE_7; 0x09 -> KeyEvent.KEYCODE_8; 0x0a -> KeyEvent.KEYCODE_9; 0x0b -> KeyEvent.KEYCODE_0
            0x0e -> KeyEvent.KEYCODE_DEL; 0x0f -> KeyEvent.KEYCODE_TAB; 0x1c -> KeyEvent.KEYCODE_ENTER
            0x1d -> KeyEvent.KEYCODE_CTRL_LEFT; 0x2a -> KeyEvent.KEYCODE_SHIFT_LEFT; 0x36 -> KeyEvent.KEYCODE_SHIFT_RIGHT
            0x38 -> KeyEvent.KEYCODE_ALT_LEFT; 0x39 -> KeyEvent.KEYCODE_SPACE
            0x10 -> KeyEvent.KEYCODE_Q; 0x11 -> KeyEvent.KEYCODE_W; 0x12 -> KeyEvent.KEYCODE_E; 0x13 -> KeyEvent.KEYCODE_R
            0x14 -> KeyEvent.KEYCODE_T; 0x15 -> KeyEvent.KEYCODE_Y; 0x16 -> KeyEvent.KEYCODE_U; 0x17 -> KeyEvent.KEYCODE_I
            0x18 -> KeyEvent.KEYCODE_O; 0x19 -> KeyEvent.KEYCODE_P; 0x1e -> KeyEvent.KEYCODE_A; 0x1f -> KeyEvent.KEYCODE_S
            0x20 -> KeyEvent.KEYCODE_D; 0x21 -> KeyEvent.KEYCODE_F; 0x22 -> KeyEvent.KEYCODE_G; 0x23 -> KeyEvent.KEYCODE_H
            0x24 -> KeyEvent.KEYCODE_J; 0x25 -> KeyEvent.KEYCODE_K; 0x26 -> KeyEvent.KEYCODE_L; 0x2c -> KeyEvent.KEYCODE_Z
            0x2d -> KeyEvent.KEYCODE_X; 0x2e -> KeyEvent.KEYCODE_C; 0x2f -> KeyEvent.KEYCODE_V; 0x30 -> KeyEvent.KEYCODE_B
            0x31 -> KeyEvent.KEYCODE_N; 0x32 -> KeyEvent.KEYCODE_M
            else -> 0
        }
        if (code == 0) return
        val bit = when (code) {
            KeyEvent.KEYCODE_SHIFT_LEFT, KeyEvent.KEYCODE_SHIFT_RIGHT -> KeyEvent.META_SHIFT_ON
            KeyEvent.KEYCODE_CTRL_LEFT, KeyEvent.KEYCODE_CTRL_RIGHT -> KeyEvent.META_CTRL_ON
            KeyEvent.KEYCODE_ALT_LEFT, KeyEvent.KEYCODE_ALT_RIGHT -> KeyEvent.META_ALT_ON
            else -> 0
        }
        if (down) modifiers = modifiers or bit else modifiers = modifiers and bit.inv()
        if (down) heldKeys.add(code) else heldKeys.remove(code)
        if (!RemoteIme.keyEvent(code, down, modifiers) && down && code == KeyEvent.KEYCODE_ESCAPE) performGlobalAction(GLOBAL_ACTION_BACK)
    }

    private fun begin(x: Float, y: Float) {
        if (stroke != null || inflight) return
        pressed = true; ending = false; lastX = x; lastY = y; pendingX = x; pendingY = y
        val path = Path().apply { moveTo(x, y) }
        val initial = GestureDescription.StrokeDescription(path, 0, 1, true)
        stroke = initial; dispatch(initial, false)
    }
    private fun move(x: Float, y: Float) { if (pressed) { pendingX = x; pendingY = y; if (!inflight) advance() } }
    private fun end(x: Float, y: Float) { if (stroke != null) { pressed = false; ending = true; pendingX = x; pendingY = y; if (!inflight) advance() } }
    private fun resetGesture() {
        for (code in heldKeys) RemoteIme.keyEvent(code, false, 0)
        heldKeys.clear(); modifiers = 0
        if (stroke != null) { pressed = false; ending = true; pendingX = lastX; pendingY = lastY; if (!inflight) advance() }
    }
    private fun advance() {
        val previous = stroke ?: return
        if (!ending && pendingX == lastX && pendingY == lastY) return
        val finalSegment = ending
        val path = Path().apply { moveTo(lastX, lastY); lineTo(pendingX, pendingY) }
        val next = try { previous.continueStroke(path, 0, 16, !finalSegment) } catch (_: IllegalArgumentException) { stroke = null; return }
        lastX = pendingX; lastY = pendingY; stroke = next
        dispatch(next, finalSegment)
    }
    private fun dispatch(segment: GestureDescription.StrokeDescription, finalSegment: Boolean) {
        inflight = true
        val gesture = GestureDescription.Builder().addStroke(segment).build()
        val accepted = dispatchGesture(gesture, object : GestureResultCallback() {
            override fun onCompleted(gestureDescription: GestureDescription?) {
                inflight = false
                if (finalSegment) { stroke = null; ending = false } else advance()
            }
            override fun onCancelled(gestureDescription: GestureDescription?) { inflight = false; stroke = null; pressed = false; ending = false }
        }, handler)
        if (!accepted) { inflight = false; stroke = null; pressed = false; ending = false }
    }
    private fun longPress(x: Float, y: Float) {
        if (stroke != null || inflight) return
        val path = Path().apply { moveTo(x, y) }
        dispatchGesture(GestureDescription.Builder().addStroke(GestureDescription.StrokeDescription(path, 0, 650)).build(), null, handler)
    }

    @Suppress("DEPRECATION")
    private fun scrollWheel(x: Float, y: Float, delta: Int) {
        if (stroke != null || inflight || delta == 0) return
        val size = Point()
        getSystemService(WindowManager::class.java).defaultDisplay.getRealSize(size)
        val maxY = (size.y - 1).coerceAtLeast(1).toFloat()
        val distance = (delta.toFloat() / 120f * 260f).coerceIn(-680f, 680f)
        val startY = y.coerceIn(48f, (maxY - 48f).coerceAtLeast(48f))
        val endY = (startY + distance).coerceIn(24f, (maxY - 24f).coerceAtLeast(24f))
        if (kotlin.math.abs(endY - startY) < 6f) return
        val path = Path().apply { moveTo(x, startY); lineTo(x, endY) }
        dispatchGesture(GestureDescription.Builder().addStroke(GestureDescription.StrokeDescription(path, 0, 140)).build(), null, handler)
    }

    private fun commit(text: String) {
        if (RemoteIme.commit(text)) return
        val root = rootInActiveWindow ?: return
        val node = root.findFocus(AccessibilityNodeInfo.FOCUS_INPUT) ?: return
        try {
            if (!node.isEditable || node.isPassword) return
            val original = node.text?.toString() ?: ""
            if (original.length > 4096) return
            val start = node.textSelectionStart.coerceIn(0, original.length)
            val end = node.textSelectionEnd.coerceIn(start, original.length)
            val replacement = original.substring(0, start) + text + original.substring(end)
            val args = Bundle().apply { putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, replacement) }
            if (node.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, args)) {
                val cursor = start + text.length
                node.performAction(AccessibilityNodeInfo.ACTION_SET_SELECTION, Bundle().apply {
                    putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, cursor)
                    putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, cursor)
                })
            }
        } finally { @Suppress("DEPRECATION") node.recycle(); @Suppress("DEPRECATION") root.recycle() }
    }
    override fun onDestroy() {
        mutableConnected.value = false
        if (instance.get() === this) instance.clear()
        handler.removeCallbacks(poll)
        Network.allowControl(false)
        resetGesture()
        super.onDestroy()
    }
}
