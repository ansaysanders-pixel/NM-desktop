package com.nmdesktop.app

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.content.res.Configuration
import android.graphics.Point
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.os.IBinder
import android.os.SystemClock
import android.view.Surface
import android.view.WindowManager
import kotlin.math.min
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow

class CaptureService : Service() {
    companion object {
        const val START = "com.nmdesktop.app.START_CAPTURE"
        const val STOP = "com.nmdesktop.app.STOP_CAPTURE"
        const val RESULT_CODE = "result_code"
        const val RESULT_DATA = "result_data"
        private val mutableStatus = MutableStateFlow("未采集")
        val status = mutableStatus.asStateFlow()
        private val mutableActive = MutableStateFlow(false)
        val active = mutableActive.asStateFlow()
        private const val CHANNEL = "capture"
    }

    private val worker = HandlerThread("nm-capture")
    private lateinit var handler: Handler
    private var projection: MediaProjection? = null
    private var display: VirtualDisplay? = null
    private var encoder: MediaCodec? = null
    private var inputSurface: Surface? = null
    private var running = false
    private var frames = 0
    private var lastTime = 0L
    private var description = ""
    private var captureWidth = 0
    private var captureHeight = 0
    private var sourceWidth = 0
    private var sourceHeight = 0
    private var registeredTicket: String? = null
    private var codecConfig = ByteArray(0)
    private var appliedBitrate = 8_000_000
    private var bitrateSupported = true

    private val projectionCallback = object : MediaProjection.Callback() {
        override fun onStop() {
            handler.post { stopCapture("系统已停止屏幕采集") }
        }
        override fun onCapturedContentResize(width: Int, height: Int) {
            if (running && (width != sourceWidth || height != sourceHeight)) {
                stopCapture("屏幕方向或共享范围已改变，请重新点击允许连接本机")
            }
        }
    }

    override fun onCreate() {
        super.onCreate()
        worker.start()
        handler = Handler(worker.looper)
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, "NM Desktop 屏幕共享", NotificationManager.IMPORTANCE_LOW)
        )
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == STOP) {
            handler.post { stopCapture("本机连接已停止") }
            return START_NOT_STICKY
        }
        if (intent?.action != START) {
            stopSelf()
            return START_NOT_STICKY
        }
        val data = if (Build.VERSION.SDK_INT >= 33) {
            intent.getParcelableExtra(RESULT_DATA, Intent::class.java)
        } else {
            @Suppress("DEPRECATION")
            intent.getParcelableExtra<Intent>(RESULT_DATA)
        }
        val code = intent.getIntExtra(RESULT_CODE, 0)
        if (data == null) {
            stopSelf()
            return START_NOT_STICKY
        }
        val pending = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        val notification = android.app.Notification.Builder(this, CHANNEL)
            .setContentTitle("NM Desktop 本机连接已开放")
            .setContentText("正在共享屏幕，点击返回应用可随时停止")
            .setSmallIcon(android.R.drawable.ic_menu_view)
            .setContentIntent(pending)
            .setOngoing(true)
            .build()
        if (Build.VERSION.SDK_INT >= 29) {
            startForeground(1, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION)
        } else {
            startForeground(1, notification)
        }
        handler.post {
            if (!running) {
                try {
                    startCapture(code, data)
                } catch (_: Exception) {
                    stopCapture("无法启动屏幕编码，请检查录屏权限与设备支持。")
                }
            }
        }
        return START_NOT_STICKY
    }

    private data class EncoderSelection(
        val codec: MediaCodec,
        val surface: Surface,
        val codecName: String,
        val hardware: Boolean,
        val width: Int,
        val height: Int,
        val fps: Int
    )

    private fun computeDims(srcW: Int, srcH: Int, maxLong: Double, maxShort: Double, align: Int): Pair<Int, Int> {
        val scale = min(1.0, min(maxLong / maxOf(srcW, srcH), maxShort / minOf(srcW, srcH)))
        val w = ((srcW * scale).toInt() / align * align).coerceAtLeast(align)
        val h = ((srcH * scale).toInt() / align * align).coerceAtLeast(align)
        return Pair(w, h)
    }

    private fun selectAndStartEncoder(srcW: Int, srcH: Int): EncoderSelection {
        val allCodecs = MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.filter { info ->
            info.isEncoder &&
                info.supportedTypes.any { it.equals(MediaFormat.MIMETYPE_VIDEO_AVC, ignoreCase = true) } &&
                runCatching {
                    info.getCapabilitiesForType(MediaFormat.MIMETYPE_VIDEO_AVC)
                        .colorFormats.contains(MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
                }.getOrDefault(false)
        }.sortedByDescending { info ->
            if (Build.VERSION.SDK_INT >= 29 && info.isHardwareAccelerated) 1 else 0
        }
        require(allCodecs.isNotEmpty()) { "未找到支持 Surface 的 H.264 编码器" }

        val dim1080p16 = computeDims(srcW, srcH, 1920.0, 1088.0, 16)
        val dim1080p2 = computeDims(srcW, srcH, 1920.0, 1080.0, 2)
        val dim720p16 = computeDims(srcW, srcH, 1280.0, 720.0, 16)
        val candidates = listOf(
            Triple(dim1080p16.first, dim1080p16.second, 60),
            Triple(dim1080p2.first, dim1080p2.second, 60),
            Triple(dim1080p16.first, dim1080p16.second, 30),
            Triple(dim720p16.first, dim720p16.second, 60),
            Triple(dim720p16.first, dim720p16.second, 30)
        ).distinct()

        for ((width, height, fps) in candidates) {
            for (info in allCodecs) {
                var codec: MediaCodec? = null
                var surface: Surface? = null
                try {
                    val format = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, width, height).apply {
                        setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
                        setInteger(MediaFormat.KEY_BIT_RATE, 8_000_000)
                        setInteger(MediaFormat.KEY_FRAME_RATE, fps)
                        setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 1)
                    }
                    val created = MediaCodec.createByCodecName(info.name)
                    codec = created
                    created.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
                    val input = created.createInputSurface()
                    surface = input
                    created.start()
                    val isHw = Build.VERSION.SDK_INT >= 29 && info.isHardwareAccelerated
                    return EncoderSelection(created, input, info.name, isHw, width, height, fps)
                } catch (_: Exception) {
                    runCatching { surface?.release() }
                    runCatching { codec?.release() }
                }
            }
        }
        error("无法初始化适配当前屏幕尺寸的 H.264 编码器")
    }

    @Suppress("DEPRECATION")
    private fun startCapture(code: Int, data: Intent) {
        val window = getSystemService(WindowManager::class.java)
        val size = Point()
        window.defaultDisplay.getRealSize(size)
        sourceWidth = size.x
        sourceHeight = size.y
        require(size.x > 0 && size.y > 0) { "屏幕尺寸无效" }

        val selected = selectAndStartEncoder(size.x, size.y)
        encoder = selected.codec
        inputSurface = selected.surface
        val width = selected.width
        val height = selected.height

        val p = getSystemService(MediaProjectionManager::class.java).getMediaProjection(code, data)
        projection = p
        p.registerCallback(projectionCallback, handler)
        val density = resources.displayMetrics.densityDpi
        display = p.createVirtualDisplay(
            "NM Desktop",
            width,
            height,
            density,
            DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,
            inputSurface,
            null,
            handler
        )
        running = true
        mutableActive.value = true
        captureWidth = width
        captureHeight = height
        registeredTicket = null
        codecConfig = ByteArray(0)
        appliedBitrate = 8_000_000
        bitrateSupported = true
        val codecType = if (selected.hardware) "硬件编码" else "兼容编码"
        description = "${width}×${height} · ${selected.fps} fps ($codecType)"
        frames = 0
        lastTime = SystemClock.elapsedRealtime()
        mutableStatus.value = "本机已开放 · $description"
        handler.post(drain)
    }

    private val drain = object : Runnable {
        override fun run() {
            val codec = encoder ?: return
            if (!running) return
            try {
                val network = Network.status.value
                if (network.running && network.ticket != registeredTicket) {
                    if (NativeCore.beginCapture(captureWidth, captureHeight)) {
                        registeredTicket = network.ticket
                        Network.applySavedControlState()
                    } else {
                        registeredTicket = null
                    }
                } else if (!network.running) {
                    registeredTicket = null
                }
                if (registeredTicket != null && NativeCore.takeKeyframeRequest()) {
                    codec.setParameters(Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0) })
                }
                if (registeredTicket != null) {
                    val bitrate = NativeCore.targetBitrate()
                    if (bitrate in 100_000..100_000_000 && bitrate != appliedBitrate) {
                        bitrateSupported = runCatching {
                            codec.setParameters(Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_VIDEO_BITRATE, bitrate) })
                        }.isSuccess
                        appliedBitrate = bitrate
                    }
                }
                val info = MediaCodec.BufferInfo()
                while (true) {
                    val index = codec.dequeueOutputBuffer(info, 0)
                    if (index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                        fun config(name: String): ByteArray {
                            val buffer = codec.outputFormat.getByteBuffer(name)?.duplicate() ?: return ByteArray(0)
                            return ByteArray(buffer.remaining()).also { buffer.get(it) }
                        }
                        codecConfig = config("csd-0") + config("csd-1")
                        continue
                    }
                    if (index < 0) break
                    val config = info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0
                    val keyframe = info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0
                    if (info.size > 0 && !config) frames++
                    if (info.size > 0 && (config || (registeredTicket != null && NativeCore.hasViewer()))) {
                        val buffer = codec.getOutputBuffer(index)?.duplicate() ?: error("无法访问编码缓冲区")
                        buffer.position(info.offset)
                        buffer.limit(info.offset + info.size)
                        val bytes = ByteArray(info.size).also { buffer.get(it) }
                        if (config) {
                            codecConfig = bytes
                        } else {
                            val frame = if (keyframe && codecConfig.isNotEmpty()) codecConfig + bytes else bytes
                            if (!NativeCore.publishVideo(frame, info.presentationTimeUs, keyframe)) {
                                codec.setParameters(Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0) })
                            }
                        }
                    }
                    codec.releaseOutputBuffer(index, false)
                }
                val now = SystemClock.elapsedRealtime()
                if (now - lastTime >= 1000) {
                    val fps = frames * 1000.0 / (now - lastTime)
                    val bitrateInfo = if (bitrateSupported) "${appliedBitrate / 1000} kbps" else "固定码率"
                    mutableStatus.value = if (NativeCore.hasViewer()) {
                        "远端已连接 · $description · ${"%.1f".format(fps)} fps · $bitrateInfo"
                    } else {
                        "等待连接 · $description"
                    }
                    frames = 0
                    lastTime = now
                }
                handler.postDelayed(this, 5)
            } catch (_: Exception) {
                stopCapture("画面编码中断，请重新开启本机连接。")
            }
        }
    }

    private fun stopCapture(message: String) {
        val wasActive = running || mutableActive.value
        running = false
        mutableActive.value = false
        handler.removeCallbacks(drain)
        if (registeredTicket != null && Network.status.value.ticket == registeredTicket) {
            runCatching { NativeCore.endCapture() }
        }
        registeredTicket = null
        display?.release()
        display = null
        runCatching { projection?.unregisterCallback(projectionCallback) }
        runCatching { projection?.stop() }
        projection = null
        runCatching { encoder?.stop() }
        runCatching { encoder?.release() }
        encoder = null
        inputSurface?.release()
        inputSurface = null
        mutableStatus.value = message
        if (wasActive) {
            Network.onCaptureStopped()
        }
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    override fun onDestroy() {
        handler.post {
            stopCapture("已停止采集")
            worker.quitSafely()
        }
        super.onDestroy()
    }

    @Suppress("DEPRECATION")
    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        val size = Point()
        getSystemService(WindowManager::class.java).defaultDisplay.getRealSize(size)
        handler.post {
            if (running && (size.x != sourceWidth || size.y != sourceHeight)) {
                stopCapture("屏幕方向已改变，请重新授权采集")
            }
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null
}
