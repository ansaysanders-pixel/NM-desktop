package com.nmdesktop.app

import android.content.Context

object NativeCore {
    init { System.loadLibrary("nm_core_net_probe") }
    @JvmStatic external fun ticketPeer(ticket: String): String
    @JvmStatic external fun start(
        context: Context,
        identity: ByteArray,
        code: String,
        longCode: ByteArray,
        deviceId: String,
        deviceName: String,
        receiveDir: String
    ): String
    @JvmStatic external fun setReceiveDir(receiveDir: String): Boolean
    @JvmStatic external fun pollHostEvent(): String?
    @JvmStatic external fun deriveLong(code: String): ByteArray?
    @JvmStatic external fun ping(ticket: String, code: String, longCode: Boolean): String
    @JvmStatic external fun probeTickets(tickets: String): String
    @JvmStatic external fun sendFileFd(
        ticket: String,
        code: String,
        longCode: Boolean,
        fd: Int,
        fileName: String,
        fileSize: Long
    ): String
    @JvmStatic external fun stop(): String
    @JvmStatic external fun openView(ticket: String, code: String, longCode: Boolean): String
    @JvmStatic external fun reconnectView(): String
    @JvmStatic external fun nextFrame(): ByteArray?
    @JvmStatic external fun requestKeyframe(): String
    @JvmStatic external fun closeView(): String
    @JvmStatic external fun mouse(x: Int, y: Int, action: Int): Boolean
    @JvmStatic external fun wheel(x: Int, y: Int, delta: Int): Boolean
    @JvmStatic external fun key(scan: Int, extended: Boolean, down: Boolean): Boolean
    @JvmStatic external fun text(text: String): Boolean
    @JvmStatic external fun beginCapture(width: Int, height: Int): Boolean
    @JvmStatic external fun endCapture()
    @JvmStatic external fun hasViewer(): Boolean
    @JvmStatic external fun takeKeyframeRequest(): Boolean
    @JvmStatic external fun targetBitrate(): Int
    @JvmStatic external fun publishVideo(data: ByteArray, pts: Long, keyframe: Boolean): Boolean
    @JvmStatic external fun allowControl(allowed: Boolean): Boolean
    @JvmStatic external fun pollControl(): ByteArray?
    @JvmStatic external fun pathInfo(): String
}
