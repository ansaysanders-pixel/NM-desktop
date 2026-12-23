package com.nmdesktop.app

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import java.security.SecureRandom
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

data class NetworkStatus(
    val running: Boolean = false,
    val busy: Boolean = false,
    val viewerOpen: Boolean = false,
    val ticket: String = "",
    val allowControl: Boolean = false,
    val wantControl: Boolean = false,
    val hostMessage: String = "本机暂未开放连接",
    val hostError: Boolean = false,
    val clientMessage: String = "等待发起跨端连接",
    val clientError: Boolean = false
)

data class PendingAuthPrompt(
    val mode: String,
    val ticket: String,
    val peer: String,
    val sendUri: Uri? = null,
    val remembersLongCode: Boolean = false,
    val errorHint: String? = null
)

object Network {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val mutable = MutableStateFlow(NetworkStatus())
    val status = mutable.asStateFlow()

    private val mutableCode = MutableStateFlow(generateCode())
    val verificationCode = mutableCode.asStateFlow()

    private val mutableLong = MutableStateFlow(false)
    val longConfigured = mutableLong.asStateFlow()

    private val mutablePrompt = MutableStateFlow<PendingAuthPrompt?>(null)
    val authPrompt = mutablePrompt.asStateFlow()

    private var appContext: Context? = null
    private var eventJob: Job? = null

    private val codeFormat = Regex("^[A-Za-z0-9]{6,32}$")
    private val longFormat = Regex("^[A-Za-z0-9]{8,32}$")
    private val ticketFormat = Regex("^[A-Za-z0-9]{1,8192}$")
    private val pingFormat = Regex("^\\d+(?:\\.\\d+)? ms$")

    fun initialize(context: Context) {
        val ctx = context.applicationContext
        appContext = ctx
        FileTransferStore.init(ctx)
        RecentConnectionsStore.ensureLoaded(ctx)
        readLongState(ctx)
        val savedControl = FileTransferStore.readAllowControlPref(ctx)
        mutable.update { it.copy(wantControl = savedControl) }
    }

    fun localDeviceName(context: Context): String {
        val custom = runCatching {
            Settings.Global.getString(context.contentResolver, "device_name")
        }.getOrNull()?.trim()?.takeIf { it.isNotEmpty() }
        if (custom != null) return custom
        val manufacturer = Build.MANUFACTURER?.trim().orEmpty()
        val model = Build.MODEL?.trim().orEmpty()
        return if (model.startsWith(manufacturer, ignoreCase = true)) model
        else "$manufacturer $model".trim().ifEmpty { "Android 设备" }
    }

    fun formatDeviceId(raw: String?): String {
        if (raw.isNullOrEmpty()) return "正在读取…"
        return if (raw.length == 10) "${raw.substring(0, 3)} ${raw.substring(3, 6)} ${raw.substring(6)}" else raw
    }

    private fun generateCode(): String {
        val alphabet = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789"
        val random = ByteArray(8).also { SecureRandom().nextBytes(it) }
        return try {
            random.map { alphabet[it.toInt() and 31] }.joinToString("")
        } finally {
            random.fill(0)
        }
    }

    fun validCode(code: String): Boolean = codeFormat.matches(code)
    fun validLongCode(code: String): Boolean = longFormat.matches(code)

    fun changeCode(value: String? = null) {
        if (!CaptureService.active.value && !mutable.value.busy) {
            mutableCode.value = value?.take(32) ?: generateCode()
        }
    }

    fun readLongState(context: Context) {
        mutableLong.value = LongCodeStore.exists(context.applicationContext)
    }

    @Synchronized
    fun setWantControl(context: Context, wanted: Boolean) {
        FileTransferStore.saveAllowControlPref(context, wanted)
        if (!wanted) ControlService.resetActive()
        // Authorization is a persistent user decision: it must survive viewer
        // disconnects and accessibility-service restarts, never be re-armed per session.
        val applied = if (mutable.value.running) runCatching { NativeCore.allowControl(wanted) }.getOrDefault(false) else false
        mutable.update {
            it.copy(
                wantControl = wanted,
                allowControl = wanted && applied,
                hostMessage = if (CaptureService.active.value) {
                    if (wanted && applied) "等待连接 · 允许查看和操作" else "等待连接 · 仅允许查看"
                } else it.hostMessage,
                hostError = false
            )
        }
    }

    fun applySavedControlState() {
        val wanted = mutable.value.wantControl
        val applied = if (mutable.value.running) runCatching { NativeCore.allowControl(wanted) }.getOrDefault(false) else false
        mutable.update {
            it.copy(
                allowControl = wanted && applied,
                hostMessage = if (CaptureService.active.value) {
                    if (wanted && applied) "等待连接 · 允许查看和操作" else "等待连接 · 仅允许查看"
                } else it.hostMessage,
                hostError = false
            )
        }
    }

    @Synchronized
    fun allowControl(allowed: Boolean) {
        if (!allowed) ControlService.resetActive()
        // Called when the accessibility service goes away. Do not revoke the
        // persistent authorization in the network core; simply keep the
        // preference so control resumes automatically when the service returns.
        val effective = mutable.value.wantControl && mutable.value.running
        val applied = if (mutable.value.running) runCatching { NativeCore.allowControl(effective) }.getOrDefault(false) else false
        mutable.update { it.copy(allowControl = effective && applied) }
    }

    @Synchronized
    fun manageLong(context: Context, code: String?) {
        if (mutable.value.busy || CaptureService.active.value) return
        if (code != null && !longFormat.matches(code)) {
            mutable.update { it.copy(hostMessage = "长期验证码需为 8 至 32 位英文字母或数字。", hostError = true) }
            return
        }
        mutable.update { it.copy(busy = true, hostMessage = "正在更新长期验证码…", hostError = false) }
        scope.launch {
            try {
                if (mutable.value.running && !mutable.value.viewerOpen) {
                    runCatching { NativeCore.stop() }
                    mutable.update { it.copy(running = false, ticket = "") }
                }
                if (code == null) {
                    LongCodeStore.clear(context.applicationContext)
                } else {
                    val derived = NativeCore.deriveLong(code) ?: error("无法派生长期验证码")
                    try {
                        LongCodeStore.save(context.applicationContext, derived)
                    } finally {
                        derived.fill(0)
                    }
                }
                readLongState(context)
                mutable.update {
                    it.copy(
                        hostMessage = if (code == null) "长期验证码已关闭。" else "长期验证码已启用。",
                        hostError = false
                    )
                }
            } catch (_: Exception) {
                mutable.update { it.copy(hostMessage = "无法更新长期验证码，请重试。", hostError = true) }
            } finally {
                mutable.update { it.copy(busy = false) }
            }
        }
    }

    private fun ensureEndpoint(context: Context, code: String, forceFreshHost: Boolean = false) {
        val ctx = context.applicationContext
        appContext = ctx
        if (mutable.value.running) {
            if (!forceFreshHost || mutable.value.viewerOpen) {
                NativeCore.setReceiveDir(FileTransferStore.activeNativeReceiveDir(ctx))
                return
            }
            runCatching { NativeCore.stop() }
            mutable.update { it.copy(running = false, ticket = "") }
        }
        val effectiveCode = if (codeFormat.matches(code)) code else generateCode().also { mutableCode.value = it }
        val deviceId = runCatching { DeviceNumber.read(ctx) }.getOrDefault("0")
        val deviceName = localDeviceName(ctx)
        val receiveDir = FileTransferStore.activeNativeReceiveDir(ctx)
        val key = IdentityStore.loadOrCreate(ctx)
        val result = try {
            val credential = LongCodeStore.read(ctx)
            try {
                NativeCore.start(ctx, key, effectiveCode, credential, deviceId, deviceName, receiveDir)
            } finally {
                credential.fill(0)
            }
        } finally {
            key.fill(0)
        }
        check(result.startsWith("ok:")) { "无法初始化加密网络端点" }
        val ticket = result.removePrefix("ok:")
        check(ticketFormat.matches(ticket))
        val effectiveControl = mutable.value.wantControl
        val appliedControl = if (effectiveControl) runCatching { NativeCore.allowControl(true) }.getOrDefault(false) else false
        mutable.update {
            it.copy(
                running = true,
                ticket = ticket,
                allowControl = effectiveControl && appliedControl
            )
        }
        startEventPoller()
    }

    private fun startEventPoller() {
        if (eventJob?.isActive == true) return
        eventJob = scope.launch {
            while (isActive && mutable.value.running) {
                while (true) {
                    val evt = runCatching { NativeCore.pollHostEvent() }.getOrNull() ?: break
                    handleHostEvent(evt)
                }
                delay(240)
            }
        }
    }

    private fun handleHostEvent(event: String) {
        val ctx = appContext
        when {
            event == "viewer_connected" -> {
                applySavedControlState()
                mutable.update { it.copy(hostMessage = "远端伙伴设备已接入", hostError = false) }
            }
            event == "viewer_disconnected" -> {
                if (CaptureService.active.value) {
                    mutable.update {
                        it.copy(
                            hostMessage = if (it.allowControl) "等待连接 · 允许查看和操作" else "等待连接 · 仅允许查看",
                            hostError = false
                        )
                    }
                }
            }
            event.startsWith("file_received:") -> {
                val rest = event.removePrefix("file_received:")
                val sep = rest.indexOf(':')
                val fileName = if (sep > 0) rest.substring(sep + 1) else rest
                val installed = ctx != null && FileTransferStore.isApkName(fileName) &&
                    FileTransferStore.installStagedApk(ctx, fileName)
                if (installed) {
                    mutable.update { it.copy(hostMessage = "已收到 APK：$fileName，已启动系统安装器。", hostError = false) }
                } else {
                    val savedNote = if (ctx != null) FileTransferStore.exportReceivedFile(ctx, fileName) else fileName
                    mutable.update { it.copy(hostMessage = "已收到文件：$savedNote", hostError = false) }
                }
            }
            event == "file_failed" -> {
                mutable.update { it.copy(hostMessage = "文件接收中断或已存在同名文件。", hostError = true) }
            }
        }
    }

    @Synchronized
    fun startHostAfterPermission(context: Context, resultCode: Int, data: Intent) {
        if (mutable.value.busy) return
        val code = mutableCode.value
        if (!codeFormat.matches(code)) {
            mutable.update { it.copy(hostMessage = "验证码需为 6 至 32 位英文字母或数字。", hostError = true) }
            return
        }
        mutable.update { it.copy(busy = true, hostMessage = "正在准备本机加密端点…", hostError = false) }
        val serviceIntent = Intent(context.applicationContext, CaptureService::class.java)
            .setAction(CaptureService.START)
            .putExtra(CaptureService.RESULT_CODE, resultCode)
            .putExtra(CaptureService.RESULT_DATA, data)
        try {
            context.applicationContext.startForegroundService(serviceIntent)
        } catch (_: Exception) {
            mutable.update { it.copy(busy = false, hostMessage = "无法启动屏幕共享服务，请重试。", hostError = true) }
            return
        }
        scope.launch {
            try {
                ensureEndpoint(context, code, forceFreshHost = true)
                mutable.update {
                    it.copy(
                        hostMessage = if (it.allowControl) "等待连接 · 允许查看和操作" else "等待连接 · 仅允许查看",
                        hostError = false
                    )
                }
            } catch (_: Exception) {
                runCatching {
                    context.applicationContext.startService(
                        Intent(context.applicationContext, CaptureService::class.java).setAction(CaptureService.STOP)
                    )
                }
                mutable.update { it.copy(hostMessage = "无法开启本机连接，请检查网络后重试。", hostError = true) }
            } finally {
                mutable.update { it.copy(busy = false) }
            }
        }
    }

    @Synchronized
    fun stopHost(context: Context) {
        ControlService.resetActive()
        runCatching {
            context.applicationContext.startService(
                Intent(context.applicationContext, CaptureService::class.java).setAction(CaptureService.STOP)
            )
        }
        onCaptureStopped()
    }

    @Synchronized
    fun onCaptureStopped() {
        ControlService.resetActive()
        if (!mutable.value.running) {
            mutable.update { it.copy(allowControl = false, hostMessage = "本机暂未开放连接", hostError = false) }
            return
        }
        if (mutable.value.viewerOpen || mutable.value.busy) {
            // Keep the persisted authorization; capture will re-register it.
            applySavedControlState()
            mutable.update { it.copy(hostMessage = "本机屏幕共享已停止", hostError = false) }
            return
        }
        mutable.update { it.copy(busy = true) }
        scope.launch {
            eventJob?.cancel()
            runCatching { NativeCore.stop() }
            mutable.update {
                it.copy(
                    running = false,
                    busy = false,
                    ticket = "",
                    allowControl = false,
                    hostMessage = "本机暂未开放连接",
                    hostError = false
                )
            }
        }
    }

    fun dismissAuthPrompt() {
        mutablePrompt.value = null
    }

    @Synchronized
    fun initiateOutgoing(
        context: Context,
        rawTarget: String,
        mode: String,
        selection: RecentEntry? = null,
        sendUri: Uri? = null
    ) {
        if (mutable.value.busy || mutable.value.viewerOpen) return
        val ctx = context.applicationContext
        var chosen = selection
        var target = rawTarget.trim()
        val strippedDigits = target.replace(" ", "").replace("-", "")
        if (chosen == null && RecentConnectionsStore.validNumber(strippedDigits)) {
            val (found, ambiguous) = RecentConnectionsStore.findByNumber(ctx, strippedDigits)
            if (ambiguous) {
                mutable.update { it.copy(clientMessage = "此设备 ID 对应多条记录，请从最近连接列表中选择。", clientError = true) }
                return
            }
            if (found == null) {
                mutable.update { it.copy(clientMessage = "首次连接这台设备时，请先粘贴对方的连接凭据。", clientError = true) }
                return
            }
            chosen = found
        }
        if (chosen != null) {
            if (chosen.ticket == null) {
                mutable.update { it.copy(clientMessage = "此历史记录需要重新粘贴一次对方的连接凭据。", clientError = true) }
                return
            }
            target = chosen.ticket
        }
        if (!RecentConnectionsStore.validTicket(target)) {
            mutable.update { it.copy(clientMessage = "请输入已保存的十位设备 ID，或粘贴完整的连接凭据。", clientError = true) }
            return
        }

        mutable.update { it.copy(busy = true, clientMessage = "正在核验伙伴连接凭据…", clientError = false) }
        scope.launch {
            val peerResp = runCatching { NativeCore.ticketPeer(target) }.getOrDefault("")
            val peer = peerResp.takeIf { it.startsWith("ok:") }?.removePrefix("ok:")
            if (!RecentConnectionsStore.validPeer(peer) || (chosen != null && peer != chosen.peer)) {
                mutable.update {
                    it.copy(
                        busy = false,
                        clientMessage = "连接凭据无法通过校验，请重新粘贴对方当前的连接凭据。",
                        clientError = true
                    )
                }
                return@launch
            }
            val validPeer = peer!!
            val remembered = RecentConnectionsStore.readCode(RecentConnectionsStore.find(ctx, validPeer))
            mutable.update { it.copy(busy = false) }
            if (remembered != null) {
                executeOutgoing(
                    context = ctx,
                    mode = mode,
                    ticket = target,
                    peer = validPeer,
                    code = remembered,
                    useLong = true,
                    usedRemembered = true,
                    sendUri = sendUri
                )
            } else {
                mutablePrompt.value = PendingAuthPrompt(
                    mode = mode,
                    ticket = target,
                    peer = validPeer,
                    sendUri = sendUri,
                    remembersLongCode = mode == "remote" || mode == "watch"
                )
            }
        }
    }

    @Synchronized
    fun submitAuthPrompt(context: Context, code: String, useLong: Boolean) {
        val prompt = mutablePrompt.value ?: return
        val valid = if (useLong) longFormat.matches(code) else codeFormat.matches(code)
        if (!valid) {
            mutablePrompt.value = prompt.copy(
                errorHint = if (useLong) "请输入 8 至 32 位英文字母或数字长期验证码。"
                else "请输入 6 至 32 位英文字母或数字临时验证码。"
            )
            return
        }
        mutablePrompt.value = null
        executeOutgoing(
            context = context.applicationContext,
            mode = prompt.mode,
            ticket = prompt.ticket,
            peer = prompt.peer,
            code = code,
            useLong = useLong,
            usedRemembered = false,
            sendUri = prompt.sendUri
        )
    }

    private fun executeOutgoing(
        context: Context,
        mode: String,
        ticket: String,
        peer: String,
        code: String,
        useLong: Boolean,
        usedRemembered: Boolean,
        sendUri: Uri?
    ) {
        if (mutable.value.busy) return
        val progressMsg = when (mode) {
            "ping" -> "正在测试端到端延迟…"
            "send" -> "正在加密传输文件并校验完整性…"
            "watch" -> "正在建立观看会话…"
            else -> "正在连接远端伙伴设备…"
        }
        mutable.update { it.copy(busy = true, clientMessage = progressMsg, clientError = false) }
        scope.launch {
            var opened = false
            try {
                ensureEndpoint(context, mutableCode.value, forceFreshHost = false)
                when (mode) {
                    "ping" -> {
                        val res = NativeCore.ping(ticket, code, useLong)
                        if (res.contains("AUTH_REJECTED")) throw AuthRejectedException()
                        check(res.startsWith("ok:"))
                        val latency = res.removePrefix("ok:")
                        check(pingFormat.matches(latency))
                        mutable.update { it.copy(clientMessage = "连接验证通过 · 往返延迟 $latency", clientError = false) }
                    }
                    "send" -> {
                        val uri = sendUri ?: error("未选择要发送的文件")
                        val prepared = FileTransferStore.prepareSendFile(context, uri).getOrThrow()
                        val res = NativeCore.sendFileFd(ticket, code, useLong, prepared.fd, prepared.name, prepared.size)
                        if (res.contains("AUTH_REJECTED")) throw AuthRejectedException()
                        check(res.startsWith("ok:")) { res.removePrefix("err:") }
                        mutable.update {
                            it.copy(
                                clientMessage = "文件「${prepared.name}」已发送，对方已校验保存。",
                                clientError = false
                            )
                        }
                    }
                    else -> {
                        val watchOnly = mode == "watch"
                        val res = NativeCore.openView(ticket, code, useLong)
                        if (res.contains("AUTH_REJECTED")) throw AuthRejectedException()
                        check(res.startsWith("ok:"))
                        opened = true
                        val parts = res.removePrefix("ok:").split(':', limit = 6)
                        require(parts.size >= 3)
                        val width = parts[0].toInt()
                        val height = parts[1].toInt()
                        val hostAllowsInput = parts[2] == "1"
                        val remotePeer = parts.getOrNull(3)?.takeIf { RecentConnectionsStore.validPeer(it) } ?: peer
                        val remoteNumber = parts.getOrNull(4)?.takeIf { it != "0" && RecentConnectionsStore.validNumber(it) }
                        val remoteName = parts.getOrNull(5)?.takeIf { it.isNotBlank() }
                        val saveLong = if (useLong && !usedRemembered) code else null
                        RecentConnectionsStore.record(
                            context = context,
                            peer = remotePeer,
                            ticket = ticket,
                            number = remoteNumber,
                            name = remoteName,
                            watchOnly = watchOnly,
                            newLongCode = saveLong
                        )
                        mutable.update {
                            it.copy(
                                viewerOpen = true,
                                clientMessage = if (watchOnly) "正在观看远端画面" else "已打开远程控制会话",
                                clientError = false
                            )
                        }
                        val intent = Intent(context, ViewerActivity::class.java)
                            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                            .putExtra("width", width)
                            .putExtra("height", height)
                            .putExtra("allowControl", hostAllowsInput && !watchOnly)
                            .putExtra("remoteName", remoteName ?: "")
                        context.startActivity(intent)
                    }
                }
            } catch (_: AuthRejectedException) {
                if (usedRemembered) {
                    RecentConnectionsStore.forgetCode(context, peer)
                    mutable.update { it.copy(clientMessage = "对方未接受已记住的长期验证码，请重新输入。", clientError = true) }
                    mutablePrompt.value = PendingAuthPrompt(
                        mode = mode,
                        ticket = ticket,
                        peer = peer,
                        sendUri = sendUri,
                        remembersLongCode = mode == "remote" || mode == "watch",
                        errorHint = "对方未接受已记住的长期验证码，请重新输入。"
                    )
                } else {
                    mutable.update { it.copy(clientMessage = "验证码未通过验证，请核对后重试。", clientError = true) }
                }
            } catch (e: Exception) {
                if (opened) runCatching { NativeCore.closeView() }
                val fallback = if (mode == "send") {
                    e.message?.takeIf { it.contains("1 GiB") || it.contains("文件名") }
                        ?: "无法发送文件，请确认对方已开启文件接收目录且无同名文件。"
                } else {
                    "连接失败，请核对凭据、验证码和对方在线状态。"
                }
                mutable.update { it.copy(viewerOpen = false, clientMessage = fallback, clientError = true) }
            } finally {
                mutable.update { it.copy(busy = false) }
            }
        }
    }

    private class AuthRejectedException : Exception()

    fun viewerClosed() {
        val shouldStopIdleEndpoint = !CaptureService.active.value
        mutable.update { it.copy(viewerOpen = false, clientMessage = "远程会话已结束", clientError = false) }
        if (shouldStopIdleEndpoint && mutable.value.running && !mutable.value.busy) {
            scope.launch {
                eventJob?.cancel()
                runCatching { NativeCore.stop() }
                mutable.update { it.copy(running = false, ticket = "", allowControl = false) }
            }
        }
    }
}
