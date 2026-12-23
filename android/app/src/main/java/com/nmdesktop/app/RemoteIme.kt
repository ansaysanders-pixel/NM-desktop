package com.nmdesktop.app

import android.inputmethodservice.InputMethodService
import android.view.KeyEvent
import android.view.View
import android.os.SystemClock
import java.lang.ref.WeakReference

class RemoteIme : InputMethodService() {
    companion object {
        private var instance = WeakReference<RemoteIme>(null)
        fun commit(text: String): Boolean = instance.get()?.currentInputConnection?.commitText(text, 1) == true
        fun key(code: Int): Boolean {
            val connection = instance.get()?.currentInputConnection ?: return false
            val pressed = connection.sendKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, code))
            val released = connection.sendKeyEvent(KeyEvent(KeyEvent.ACTION_UP, code))
            return pressed && released
        }
        fun keyEvent(code: Int, down: Boolean, meta: Int): Boolean {
            val connection = instance.get()?.currentInputConnection ?: return false
            val now = SystemClock.uptimeMillis()
            return connection.sendKeyEvent(KeyEvent(now, now, if (down) KeyEvent.ACTION_DOWN else KeyEvent.ACTION_UP, code, 0, meta))
        }
    }
    override fun onCreate() { super.onCreate(); instance = WeakReference(this) }
    override fun onDestroy() { if (instance.get() === this) instance.clear(); super.onDestroy() }
    override fun onEvaluateFullscreenMode() = false
    override fun onCreateInputView(): View = View(this).apply { minimumHeight = 0; layoutParams = android.view.ViewGroup.LayoutParams(1, 0) }
}
