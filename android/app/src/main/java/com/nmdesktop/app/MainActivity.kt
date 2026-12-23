package com.nmdesktop.app

import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.media.projection.MediaProjectionManager
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.lifecycle.compose.collectAsStateWithLifecycle

private val ArtFont = FontFamily(
    Font(R.font.nmdesk_art, FontWeight.Normal),
    Font(R.font.nmdesk_art, FontWeight.Medium),
    Font(R.font.nmdesk_art, FontWeight.SemiBold),
    Font(R.font.nmdesk_art, FontWeight.Bold)
)

private val Ink = Color(0xFF141C2B)
private val Muted = Color(0xFF4B596E)
private val Subtle = Color(0xFF78869B)
private val Accent = Color(0xFF0A7AFF)
private val Emerald = Color(0xFF0F8A5F)
private val Danger = Color(0xFFC93545)
private val CanvasBase = Color(0xFFF4F7FB)

private val GlassColorScheme = lightColorScheme(
    primary = Accent,
    onPrimary = Color.White,
    primaryContainer = Color(0xFFE3F0FF),
    onPrimaryContainer = Ink,
    surface = Color.White,
    onSurface = Ink,
    onSurfaceVariant = Muted,
    background = CanvasBase,
    outline = Color(0xFFCBD5E1),
    error = Danger
)

private fun artisticTypography(): Typography {
    fun style(size: Int, weight: FontWeight, lineHeight: Int) = TextStyle(
        fontFamily = ArtFont,
        fontWeight = weight,
        fontSize = size.sp,
        lineHeight = lineHeight.sp,
        fontFeatureSettings = "tnum"
    )
    return Typography(
        headlineLarge = style(26, FontWeight.Bold, 34),
        headlineMedium = style(22, FontWeight.Bold, 28),
        titleLarge = style(19, FontWeight.Bold, 25),
        titleMedium = style(16, FontWeight.Bold, 22),
        bodyLarge = style(15, FontWeight.Normal, 22),
        bodyMedium = style(14, FontWeight.Normal, 20),
        bodySmall = style(12, FontWeight.Normal, 18),
        labelLarge = style(14, FontWeight.SemiBold, 20),
        labelMedium = style(12, FontWeight.SemiBold, 16)
    )
}

class MainActivity : ComponentActivity() {
    private var requestInFlight by mutableStateOf(false)
    private var localNotice by mutableStateOf("")
    private var pendingSendTarget: String = ""
    private var pendingSendEntry: RecentEntry? = null

    private val capturePermission = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        requestInFlight = false
        val data = result.data
        if (result.resultCode == Activity.RESULT_OK && data != null) {
            localNotice = ""
            Network.startHostAfterPermission(applicationContext, result.resultCode, data)
        } else {
            localNotice = "录屏授权未通过，本机连接未开放。"
        }
    }

    private val fileSendPicker = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            Network.initiateOutgoing(
                context = applicationContext,
                rawTarget = pendingSendTarget,
                mode = "send",
                selection = pendingSendEntry,
                sendUri = uri
            )
        }
        pendingSendEntry = null
    }

    private val receiveFolderPicker = registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { treeUri ->
        if (treeUri != null) {
            FileTransferStore.enableCustomTree(applicationContext, treeUri)
            localNotice = "已启用自定义文件接收目录。"
        }
    }

    private fun requestHostStart() {
        if (requestInFlight) return
        val code = Network.verificationCode.value
        if (!Network.validCode(code)) {
            localNotice = "临时验证码需为 6 至 32 位英文字母或数字。"
            return
        }
        requestInFlight = true
        localNotice = ""
        try {
            val manager = getSystemService(MediaProjectionManager::class.java)
            capturePermission.launch(manager.createScreenCaptureIntent())
        } catch (_: Exception) {
            requestInFlight = false
            localNotice = "无法打开系统录屏授权。"
        }
    }

    private fun copyText(label: String, value: String, successNotice: String) {
        if (value.isBlank()) return
        runCatching {
            getSystemService(ClipboardManager::class.java)
                .setPrimaryClip(ClipData.newPlainText(label, value))
        }.onSuccess {
            localNotice = successNotice
        }.onFailure {
            localNotice = "无法访问剪贴板，请重试。"
        }
    }

    private fun readClipboard(): String? {
        return runCatching {
            val cm = getSystemService(ClipboardManager::class.java)
            val clip = cm.primaryClip ?: return@runCatching null
            if (clip.itemCount <= 0) return@runCatching null
            clip.getItemAt(0).coerceToText(this)?.toString()?.trim()
        }.getOrNull()
    }

    private fun shareTicketText(ticket: String) {
        if (ticket.isBlank()) {
            localNotice = "请先点击「允许连接本机」生成连接凭据。"
            return
        }
        runCatching {
            val send = Intent(Intent.ACTION_SEND).apply {
                type = "text/plain"
                putExtra(Intent.EXTRA_TEXT, ticket)
            }
            startActivity(Intent.createChooser(send, "分享连接票据"))
        }.onFailure {
            localNotice = "无法打开系统分享面板。"
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.light(android.graphics.Color.TRANSPARENT, android.graphics.Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.light(android.graphics.Color.TRANSPARENT, android.graphics.Color.TRANSPARENT)
        )
        super.onCreate(savedInstanceState)
        Network.initialize(applicationContext)

        setContent {
            val captureActive by CaptureService.active.collectAsStateWithLifecycle()
            val captureStatus by CaptureService.status.collectAsStateWithLifecycle()
            val net by Network.status.collectAsStateWithLifecycle()
            val localCode by Network.verificationCode.collectAsStateWithLifecycle()
            val hasLongCode by Network.longConfigured.collectAsStateWithLifecycle()
            val authPrompt by Network.authPrompt.collectAsStateWithLifecycle()
            val accessibility by ControlService.connected.collectAsStateWithLifecycle()
            val recentEntries by RecentConnectionsStore.entries.collectAsStateWithLifecycle()
            val onlineMap by PresenceMonitor.online.collectAsStateWithLifecycle()
            LaunchedEffect(Unit) { PresenceMonitor.start(this) }
            val receiveConfig by FileTransferStore.config.collectAsStateWithLifecycle()

            val deviceNumber = remember { runCatching { DeviceNumber.read(applicationContext) }.getOrNull() }
            val formattedId = remember(deviceNumber) { Network.formatDeviceId(deviceNumber) }
            val deviceName = remember { Network.localDeviceName(applicationContext) }

            var selectedTab by rememberSaveable { mutableIntStateOf(0) }
            var partnerInput by rememberSaveable { mutableStateOf("") }
            var revealLocalCode by rememberSaveable { mutableStateOf(false) }
            var showTicketModal by remember { mutableStateOf(false) }
            var showGuideModal by remember { mutableStateOf(false) }
            var showSettingsModal by remember { mutableStateOf(false) }
            var showEditLongModal by remember { mutableStateOf(false) }
            var showClearLongModal by remember { mutableStateOf(false) }
            var selectedHistoryMenu by remember { mutableStateOf<RecentEntry?>(null) }

            val hostOnline = captureActive && net.ticket.isNotEmpty()

            MaterialTheme(colorScheme = GlassColorScheme, typography = remember { artisticTypography() }) {
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(
                            Brush.linearGradient(
                                colors = listOf(Color(0xFFF9FBFF), Color(0xFFEEF3FA), Color(0xFFF5F8FC)),
                                start = Offset.Zero,
                                end = Offset(1200f, 2200f)
                            )
                        )
                ) {
                    // iOS 27 Ambient Liquid Light Orbs
                    Canvas(modifier = Modifier.fillMaxSize()) {
                        drawCircle(
                            brush = Brush.radialGradient(
                                colors = listOf(Color(0x66B4D8FF), Color.Transparent),
                                center = Offset(size.width * 0.12f, size.height * 0.08f),
                                radius = size.minDimension * 0.65f
                            ),
                            radius = size.minDimension * 0.65f,
                            center = Offset(size.width * 0.12f, size.height * 0.08f)
                        )
                        drawCircle(
                            brush = Brush.radialGradient(
                                colors = listOf(Color(0x5CB8F0E0), Color.Transparent),
                                center = Offset(size.width * 0.90f, size.height * 0.30f),
                                radius = size.minDimension * 0.60f
                            ),
                            radius = size.minDimension * 0.60f,
                            center = Offset(size.width * 0.90f, size.height * 0.30f)
                        )
                        drawCircle(
                            brush = Brush.radialGradient(
                                colors = listOf(Color(0x52D6DEFF), Color.Transparent),
                                center = Offset(size.width * 0.45f, size.height * 0.88f),
                                radius = size.minDimension * 0.68f
                            ),
                            radius = size.minDimension * 0.68f,
                            center = Offset(size.width * 0.45f, size.height * 0.88f)
                        )
                    }

                    Scaffold(
                        containerColor = Color.Transparent,
                        contentWindowInsets = WindowInsets.safeDrawing
                    ) { insets ->
                        Box(
                            modifier = Modifier
                                .fillMaxSize()
                                .padding(insets),
                            contentAlignment = Alignment.TopCenter
                        ) {
                            Column(
                                modifier = Modifier
                                    .widthIn(max = 640.dp)
                                    .fillMaxWidth()
                                    .verticalScroll(rememberScrollState())
                                    .padding(horizontal = 18.dp, vertical = 14.dp),
                                verticalArrangement = Arrangement.spacedBy(16.dp)
                            ) {
                                // Top Frosted Glass Masthead
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.SpaceBetween
                                ) {
                                    Row(
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                                        modifier = Modifier.weight(1f)
                                    ) {
                                        Image(
                                            painter = painterResource(R.drawable.nmdesk_icon),
                                            contentDescription = "NMdesk 图标",
                                            modifier = Modifier
                                                .size(40.dp)
                                                .shadow(6.dp, RoundedCornerShape(12.dp), ambientColor = Accent, spotColor = Accent)
                                                .clip(RoundedCornerShape(12.dp))
                                                .border(1.dp, Color.White.copy(alpha = 0.85f), RoundedCornerShape(12.dp))
                                        )
                                        Column {
                                            Text("NMdesk", fontWeight = FontWeight.Bold, fontSize = 21.sp, color = Ink)
                                            Text(
                                                deviceName,
                                                fontSize = 12.sp,
                                                color = Muted,
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis
                                            )
                                        }
                                    }

                                    Row(
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(8.dp)
                                    ) {
                                        GlassPill(
                                            text = if (hostOnline) "● 本机可连接" else if (net.busy && captureActive) "◌ 准备中" else "○ 未开放",
                                            textColor = if (hostOnline) Emerald else Muted,
                                            onClick = { selectedTab = 1 }
                                        )
                                        GlassPill(text = "设置", onClick = { showSettingsModal = true })
                                    }
                                }

                                // Segmented Liquid Glass Navigation Pill
                                GlassSegmentedBar(
                                    options = listOf("远控伙伴", "本机授权", "最近与状态"),
                                    selectedIndex = selectedTab,
                                    onSelect = { selectedTab = it }
                                )

                                if (selectedTab == 0) {
                                    PartnerControlCard(
                                        partnerInput = partnerInput,
                                        onInputChange = { partnerInput = it.take(8192) },
                                        onPasteTicket = {
                                            val clip = readClipboard()
                                            if (!clip.isNullOrBlank()) {
                                                partnerInput = clip.take(8192)
                                            }
                                        },
                                        onShowGuide = { showGuideModal = true },
                                        busy = net.busy || net.viewerOpen,
                                        clientMessage = net.clientMessage,
                                        clientError = net.clientError,
                                        onConnect = {
                                            Network.initiateOutgoing(applicationContext, partnerInput, "remote")
                                        },
                                        onWatch = {
                                            Network.initiateOutgoing(applicationContext, partnerInput, "watch")
                                        },
                                        onSendFile = {
                                            val clean = partnerInput.trim()
                                            if (clean.isEmpty()) {
                                                localNotice = ""
                                                Network.initiateOutgoing(applicationContext, "", "send")
                                            } else {
                                                pendingSendTarget = clean
                                                pendingSendEntry = null
                                                fileSendPicker.launch(arrayOf("*/*"))
                                            }
                                        },
                                        onOpenSettings = { showSettingsModal = true },
                                        onPing = {
                                            Network.initiateOutgoing(applicationContext, partnerInput, "ping")
                                        }
                                    )

                                    RecentConnectionsCard(
                                        entries = recentEntries,
                                        onlineMap = onlineMap,
                                        busy = net.busy || net.viewerOpen,
                                        onQuickReconnect = { entry ->
                                            partnerInput = entry.number?.let { Network.formatDeviceId(it) } ?: entry.ticket.orEmpty()
                                            Network.initiateOutgoing(
                                                applicationContext,
                                                partnerInput,
                                                if (entry.watch) "watch" else "remote",
                                                selection = entry
                                            )
                                        },
                                        onOpenMenu = { selectedHistoryMenu = it }
                                    )
                                } else if (selectedTab == 1) {
                                    LocalHostCard(
                                        deviceName = deviceName,
                                        formattedId = formattedId,
                                        rawDeviceId = deviceNumber,
                                        localCode = localCode,
                                        revealCode = revealLocalCode,
                                        onToggleReveal = { revealLocalCode = !revealLocalCode },
                                        onCodeEdit = { Network.changeCode(it) },
                                        onRefreshCode = { Network.changeCode() },
                                        onCopyId = {
                                            if (deviceNumber != null) {
                                                copyText("NMdesk 设备 ID", deviceNumber, "已复制本机十位设备 ID。")
                                            }
                                        },
                                        onCopyCode = {
                                            copyText("NMdesk 临时验证码", localCode, "已复制本机临时验证码。")
                                        },
                                        hasLongCode = hasLongCode,
                                        onEditLong = { showEditLongModal = true },
                                        onClearLong = { showClearLongModal = true },
                                        onViewTicket = { showTicketModal = true },
                                        onShareTicket = { shareTicketText(net.ticket) },
                                        onCopyTicket = {
                                            if (hostOnline) {
                                                copyText("NM Desktop 连接凭据", net.ticket, "已复制连接凭据，请连同验证码发给伙伴。")
                                            } else {
                                                localNotice = "请先点击「允许连接本机」生成连接凭据。"
                                            }
                                        },
                                        wantControl = net.wantControl,
                                        accessibilityEnabled = accessibility,
                                        onToggleControl = { wanted ->
                                            Network.setWantControl(applicationContext, wanted)
                                            if (wanted && !accessibility) {
                                                localNotice = "已保存授权；开启「NM Desktop 远程控制」无障碍服务后自动生效。"
                                                startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS))
                                            }
                                        },
                                        onOpenAccessibility = {
                                            startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS))
                                        },
                                        onOpenIme = {
                                            startActivity(Intent(Settings.ACTION_INPUT_METHOD_SETTINGS))
                                        },
                                        captureActive = captureActive,
                                        hostOnline = hostOnline,
                                        busy = net.busy || requestInFlight,
                                        onStartHost = { requestHostStart() },
                                        onStopHost = {
                                            localNotice = ""
                                            Network.stopHost(applicationContext)
                                        },
                                        statusMessage = when {
                                            localNotice.isNotEmpty() -> localNotice
                                            captureActive && net.hostMessage.isNotEmpty() && net.hostMessage != "本机暂未开放连接" -> net.hostMessage
                                            captureActive -> captureStatus
                                            else -> net.hostMessage
                                        },
                                        statusError = localNotice.contains("未") || net.hostError
                                    )
                                } else {
                                    RecentConnectionsCard(
                                        entries = recentEntries,
                                        onlineMap = onlineMap,
                                        busy = net.busy || net.viewerOpen,
                                        onQuickReconnect = { entry ->
                                            partnerInput = entry.number?.let { Network.formatDeviceId(it) } ?: entry.ticket.orEmpty()
                                            Network.initiateOutgoing(
                                                applicationContext,
                                                partnerInput,
                                                if (entry.watch) "watch" else "remote",
                                                selection = entry
                                            )
                                        },
                                        onOpenMenu = { selectedHistoryMenu = it }
                                    )

                                    SecurityStatusCard(
                                        receiveEnabled = receiveConfig.enabled,
                                        hasLongCode = hasLongCode,
                                        clientMessage = net.clientMessage,
                                        clientError = net.clientError,
                                        onCopyTicket = {
                                            if (hostOnline) {
                                                copyText("NM Desktop 连接凭据", net.ticket, "已复制本机连接凭据。")
                                                selectedTab = 1
                                            } else {
                                                showTicketModal = true
                                            }
                                        },
                                        onOpenSettings = { showSettingsModal = true }
                                    )
                                }

                                // Footer
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .padding(top = 4.dp, bottom = 8.dp),
                                    horizontalArrangement = Arrangement.SpaceBetween
                                ) {
                                    Text(
                                        text = if (hostOnline) {
                                            if (net.allowControl) "本机已开放 · 允许远程操作" else "本机已开放 · 仅允许查看"
                                        } else "本机连接未开放",
                                        fontSize = 12.sp,
                                        color = Muted
                                    )
                                    Text("Windows · arm64 Android 统一版", fontSize = 12.sp, color = Subtle)
                                }
                            }
                        }
                    }

                    // Dialog 1: Partner Verification Code Prompt
                    authPrompt?.let { prompt ->
                        PartnerAuthGlassDialog(
                            prompt = prompt,
                            onDismiss = { Network.dismissAuthPrompt() },
                            onConfirm = { enteredCode, useLong ->
                                Network.submitAuthPrompt(applicationContext, enteredCode, useLong)
                            }
                        )
                    }

                    // Dialog 2: Set / Modify Long Verification Code
                    if (showEditLongModal) {
                        EditLongCodeGlassDialog(
                            onDismiss = { showEditLongModal = false },
                            onSave = { newCode ->
                                Network.manageLong(applicationContext, newCode)
                                showEditLongModal = false
                            }
                        )
                    }

                    // Dialog 3: Clear Long Verification Code
                    if (showClearLongModal) {
                        GlassModalContainer(title = "关闭长期验证码", onDismiss = { showClearLongModal = false }) {
                            Text("关闭后，伙伴设备将不能再使用当前长期验证码连接本机。", color = Muted, style = MaterialTheme.typography.bodyMedium)
                            Spacer(Modifier.height(16.dp))
                            Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
                                GlassCtaButton(
                                    text = "确认关闭",
                                    danger = true,
                                    modifier = Modifier.weight(1f),
                                    onClick = {
                                        Network.manageLong(applicationContext, null)
                                        showClearLongModal = false
                                    }
                                )
                                GlassPill(
                                    text = "取消",
                                    modifier = Modifier.weight(1f).height(42.dp),
                                    onClick = { showClearLongModal = false }
                                )
                            }
                        }
                    }

                    // Dialog 4: View Local Connection Ticket
                    if (showTicketModal) {
                        GlassModalContainer(title = "本机连接票据", onDismiss = { showTicketModal = false }) {
                            if (hostOnline && net.ticket.isNotEmpty()) {
                                Text("将下方连接票据和验证码分别发送给可信的 Windows 或 Android 伙伴。", color = Muted, style = MaterialTheme.typography.bodyMedium)
                                Spacer(Modifier.height(10.dp))
                                Box(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .heightIn(min = 76.dp, max = 140.dp)
                                        .clip(RoundedCornerShape(16.dp))
                                        .background(Color.White.copy(alpha = 0.85f))
                                        .border(1.dp, Color(0xFFCBD5E1), RoundedCornerShape(16.dp))
                                        .verticalScroll(rememberScrollState())
                                        .padding(12.dp)
                                ) {
                                    Text(net.ticket, fontSize = 12.sp, color = Ink, lineHeight = 17.sp)
                                }
                                Spacer(Modifier.height(16.dp))
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                                    GlassCtaButton(
                                        text = "复制票据",
                                        modifier = Modifier.weight(1f),
                                        onClick = {
                                            copyText("NM Desktop 连接凭据", net.ticket, "已复制本机连接票据。")
                                            showTicketModal = false
                                        }
                                    )
                                    GlassPill(
                                        text = "分享",
                                        modifier = Modifier.height(44.dp),
                                        onClick = {
                                            shareTicketText(net.ticket)
                                            showTicketModal = false
                                        }
                                    )
                                    GlassPill(
                                        text = "关闭",
                                        modifier = Modifier.height(44.dp),
                                        onClick = { showTicketModal = false }
                                    )
                                }
                            } else {
                                Text("请先在「本机授权」页面点击「允许连接本机」，生成实时加密连接票据。", color = Muted, style = MaterialTheme.typography.bodyMedium)
                                Spacer(Modifier.height(16.dp))
                                GlassCtaButton(
                                    text = "前往本机授权",
                                    modifier = Modifier.fillMaxWidth(),
                                    onClick = {
                                        showTicketModal = false
                                        selectedTab = 1
                                    }
                                )
                            }
                        }
                    }

                    // Dialog 4b: Connection Guide
                    if (showGuideModal) {
                        GlassModalContainer(title = "连接指引", onDismiss = { showGuideModal = false }) {
                            Text(
                                "1. 在被控端（Windows 电脑或另一台 Android 手机）点击「允许连接本机」并复制连接凭据。\n\n" +
                                    "2. 在此处点「粘贴」填入连接凭据，点击「连接」后输入对方显示的临时验证码或长期验证码。\n\n" +
                                    "3. 进入远程画面后，支持双指缩放、平移查看、浮动鼠标（左键/右键/滚轮/移动手柄）、内置全功能 PC 键盘以及系统中文输入法直输。",
                                color = Muted,
                                style = MaterialTheme.typography.bodyMedium
                            )
                            Spacer(Modifier.height(16.dp))
                            GlassCtaButton(
                                text = "知道了",
                                modifier = Modifier.fillMaxWidth(),
                                onClick = { showGuideModal = false }
                            )
                        }
                    }

                    // Dialog 5: Unified Connection & Receive Settings
                    if (showSettingsModal) {
                        GlassModalContainer(title = "连接与接收设置", onDismiss = { showSettingsModal = false }) {
                            Text(
                                "开启文件接收后，允许 Windows 或 Android 伙伴发送单个不超过 1 GiB 的文件（SHA-256 完整性校验通过后才落盘）。",
                                color = Muted,
                                style = MaterialTheme.typography.bodyMedium
                            )
                            Spacer(Modifier.height(12.dp))
                            Box(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clip(RoundedCornerShape(15.dp))
                                    .background(Color.White.copy(alpha = 0.82f))
                                    .border(1.dp, Color(0xFFCBD5E1), RoundedCornerShape(15.dp))
                                    .padding(horizontal = 14.dp, vertical = 11.dp)
                            ) {
                                Text(
                                    text = receiveConfig.displayPath,
                                    color = if (receiveConfig.enabled) Emerald else Ink,
                                    fontWeight = FontWeight.Bold,
                                    fontSize = 13.sp
                                )
                            }
                            Spacer(Modifier.height(12.dp))
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                                GlassCtaButton(
                                    text = "保存至下载目录",
                                    modifier = Modifier.weight(1f),
                                    onClick = {
                                        FileTransferStore.enableSystemDownloads(applicationContext)
                                        localNotice = "已开启接收目录：Download/NMDesktop"
                                    }
                                )
                                GlassPill(
                                    text = "选定文件夹",
                                    modifier = Modifier.weight(1f).height(42.dp),
                                    onClick = {
                                        runCatching { receiveFolderPicker.launch(null) }
                                    }
                                )
                            }
                            if (receiveConfig.enabled) {
                                Spacer(Modifier.height(8.dp))
                                GlassPill(
                                    text = "关闭文件接收",
                                    textColor = Danger,
                                    modifier = Modifier.fillMaxWidth().height(40.dp),
                                    onClick = {
                                        FileTransferStore.disableReceive(applicationContext)
                                        if (captureActive) Network.stopHost(applicationContext)
                                    }
                                )
                            }
                            Spacer(Modifier.height(12.dp))
                            HorizontalDivider(color = Color(0x18141C2B))
                            Spacer(Modifier.height(10.dp))
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                                GlassPill(
                                    text = if (accessibility) "无障碍已就绪" else "开启无障碍服务",
                                    textColor = if (accessibility) Emerald else Ink,
                                    modifier = Modifier.weight(1f).height(38.dp),
                                    onClick = { startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS)) }
                                )
                                GlassPill(
                                    text = "配置远程输入法",
                                    modifier = Modifier.weight(1f).height(38.dp),
                                    onClick = { startActivity(Intent(Settings.ACTION_INPUT_METHOD_SETTINGS)) }
                                )
                            }
                            Spacer(Modifier.height(14.dp))
                            GlassPill(
                                text = "完成",
                                modifier = Modifier.fillMaxWidth().height(40.dp),
                                onClick = { showSettingsModal = false }
                            )
                        }
                    }

                    // Dialog 6: Recent Connection Action Menu
                    selectedHistoryMenu?.let { entry ->
                        GlassModalContainer(
                            title = entry.displayName(),
                            onDismiss = { selectedHistoryMenu = null }
                        ) {
                            Text(
                                "${entry.formattedNumber()} · ${entry.formattedTime()}",
                                color = Muted,
                                style = MaterialTheme.typography.bodySmall
                            )
                            Spacer(Modifier.height(14.dp))
                            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                GlassCtaButton(
                                    text = "发起远程控制",
                                    modifier = Modifier.fillMaxWidth(),
                                    onClick = {
                                        selectedHistoryMenu = null
                                        partnerInput = entry.number?.let { Network.formatDeviceId(it) } ?: entry.ticket.orEmpty()
                                        Network.initiateOutgoing(applicationContext, partnerInput, "remote", selection = entry)
                                    }
                                )
                                GlassPill(
                                    text = "以观看模式连接",
                                    modifier = Modifier.fillMaxWidth().height(40.dp),
                                    onClick = {
                                        selectedHistoryMenu = null
                                        partnerInput = entry.number?.let { Network.formatDeviceId(it) } ?: entry.ticket.orEmpty()
                                        Network.initiateOutgoing(applicationContext, partnerInput, "watch", selection = entry)
                                    }
                                )
                                GlassPill(
                                    text = "发送文件到此设备",
                                    modifier = Modifier.fillMaxWidth().height(40.dp),
                                    onClick = {
                                        selectedHistoryMenu = null
                                        pendingSendTarget = entry.ticket.orEmpty()
                                        pendingSendEntry = entry
                                        fileSendPicker.launch(arrayOf("*/*"))
                                    }
                                )
                                if (entry.hasRememberedCode) {
                                    GlassPill(
                                        text = "清除已记住的长期验证码",
                                        textColor = Danger,
                                        modifier = Modifier.fillMaxWidth().height(40.dp),
                                        onClick = {
                                            RecentConnectionsStore.forgetCode(applicationContext, entry.peer)
                                            selectedHistoryMenu = null
                                        }
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun GlassSurfaceCard(
    modifier: Modifier = Modifier,
    padding: Dp = 20.dp,
    content: @Composable ColumnScope.() -> Unit
) {
    val shape = RoundedCornerShape(26.dp)
    Surface(
        modifier = modifier
            .fillMaxWidth()
            .shadow(16.dp, shape, ambientColor = Color(0x1A162C52), spotColor = Color(0x1F162C52)),
        shape = shape,
        color = Color.White.copy(alpha = 0.74f),
        border = BorderStroke(
            1.dp,
            Brush.linearGradient(
                listOf(Color.White.copy(alpha = 0.96f), Color(0xFFC8D4E4).copy(alpha = 0.52f))
            )
        )
    ) {
        Column(
            modifier = Modifier.padding(padding),
            verticalArrangement = Arrangement.spacedBy(13.dp),
            content = content
        )
    }
}

@Composable
private fun GlassWell(
    modifier: Modifier = Modifier,
    tinted: Boolean = false,
    content: @Composable ColumnScope.() -> Unit
) {
    val shape = RoundedCornerShape(18.dp)
    Column(
        modifier = modifier
            .clip(shape)
            .background(
                if (tinted) Color(0xFFE7F2FF).copy(alpha = 0.65f)
                else Color.White.copy(alpha = 0.58f)
            )
            .border(
                1.dp,
                if (tinted) Color.White.copy(alpha = 0.92f) else Color(0xFFBCC9DB).copy(alpha = 0.45f),
                shape
            )
            .padding(horizontal = 14.dp, vertical = 11.dp),
        content = content
    )
}

@Composable
private fun GlassSegmentedBar(
    options: List<String>,
    selectedIndex: Int,
    onSelect: (Int) -> Unit
) {
    val outerShape = RoundedCornerShape(999.dp)
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .shadow(8.dp, outerShape, ambientColor = Color(0x14162C52), spotColor = Color(0x18162C52))
            .clip(outerShape)
            .background(Color.White.copy(alpha = 0.70f))
            .border(1.dp, Color.White.copy(alpha = 0.92f), outerShape)
            .padding(4.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp)
    ) {
        options.forEachIndexed { idx, title ->
            val selected = idx == selectedIndex
            val itemShape = RoundedCornerShape(999.dp)
            Box(
                modifier = Modifier
                    .weight(1f)
                    .height(38.dp)
                    .then(
                        if (selected) {
                            Modifier
                                .shadow(3.dp, itemShape, ambientColor = Color(0x18162C52))
                                .clip(itemShape)
                                .background(Color.White.copy(alpha = 0.95f))
                                .border(1.dp, Color.White, itemShape)
                        } else {
                            Modifier.clip(itemShape)
                        }
                    )
                    .clickable { onSelect(idx) },
                contentAlignment = Alignment.Center
            ) {
                Text(
                    text = title,
                    fontSize = 14.sp,
                    fontWeight = if (selected) FontWeight.Bold else FontWeight.Medium,
                    color = if (selected) Ink else Muted
                )
            }
        }
    }
}

@Composable
private fun GlassCtaButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    danger: Boolean = false
) {
    val bg = if (danger) Danger else Accent
    Button(
        onClick = onClick,
        enabled = enabled,
        shape = RoundedCornerShape(999.dp),
        colors = ButtonDefaults.buttonColors(
            containerColor = bg,
            contentColor = Color.White,
            disabledContainerColor = bg.copy(alpha = 0.42f),
            disabledContentColor = Color.White.copy(alpha = 0.85f)
        ),
        contentPadding = PaddingValues(horizontal = 20.dp, vertical = 10.dp),
        modifier = modifier.height(44.dp)
    ) {
        Text(text, fontWeight = FontWeight.Bold, fontSize = 14.sp)
    }
}

@Composable
private fun GlassPill(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    textColor: Color = Ink
) {
    val shape = RoundedCornerShape(999.dp)
    Surface(
        onClick = onClick,
        enabled = enabled,
        shape = shape,
        color = Color.White.copy(alpha = if (enabled) 0.88f else 0.45f),
        border = BorderStroke(1.dp, Color.White.copy(alpha = 0.95f)),
        shadowElevation = if (enabled) 1.dp else 0.dp,
        modifier = modifier
    ) {
        Box(
            modifier = Modifier.padding(horizontal = 13.dp, vertical = 6.dp),
            contentAlignment = Alignment.Center
        ) {
            Text(
                text = text,
                fontSize = 12.5.sp,
                fontWeight = FontWeight.SemiBold,
                color = if (enabled) textColor else Subtle,
                maxLines = 1
            )
        }
    }
}

@Composable
private fun GlassInputBox(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    modifier: Modifier = Modifier,
    readOnly: Boolean = false,
    masked: Boolean = false,
    onDone: (() -> Unit)? = null
) {
    val shape = RoundedCornerShape(18.dp)
    Box(
        modifier = modifier
            .height(46.dp)
            .clip(shape)
            .background(Color.White.copy(alpha = 0.72f))
            .border(1.dp, Color(0xFFBCC9DB).copy(alpha = 0.6f), shape)
            .padding(horizontal = 15.dp),
        contentAlignment = Alignment.CenterStart
    ) {
        if (value.isEmpty()) {
            Text(placeholder, color = Subtle, fontSize = 13.5.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        BasicTextField(
            value = value,
            onValueChange = onValueChange,
            readOnly = readOnly,
            singleLine = true,
            cursorBrush = SolidColor(Accent),
            textStyle = TextStyle(
                fontFamily = ArtFont,
                fontSize = 15.sp,
                fontWeight = FontWeight.SemiBold,
                color = Ink,
                fontFeatureSettings = "tnum"
            ),
            visualTransformation = if (masked) PasswordVisualTransformation() else VisualTransformation.None,
            keyboardOptions = KeyboardOptions(imeAction = if (onDone != null) ImeAction.Go else ImeAction.Done),
            keyboardActions = KeyboardActions(onGo = { onDone?.invoke() }, onDone = { onDone?.invoke() }),
            modifier = Modifier.fillMaxWidth()
        )
    }
}

@Composable
private fun GlassActionTile(
    title: String,
    subtitle: String,
    glyph: String,
    glyphBg: Color,
    glyphFg: Color,
    enabled: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier
) {
    val shape = RoundedCornerShape(18.dp)
    Surface(
        onClick = onClick,
        enabled = enabled,
        shape = shape,
        color = Color.White.copy(alpha = if (enabled) 0.84f else 0.45f),
        border = BorderStroke(1.dp, Color.White.copy(alpha = 0.94f)),
        shadowElevation = if (enabled) 1.dp else 0.dp,
        modifier = modifier
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 12.dp, vertical = 11.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp)
        ) {
            Box(
                modifier = Modifier
                    .size(36.dp)
                    .clip(RoundedCornerShape(12.dp))
                    .background(glyphBg)
                    .border(1.dp, Color.White.copy(alpha = 0.85f), RoundedCornerShape(12.dp)),
                contentAlignment = Alignment.Center
            ) {
                Text(glyph, color = glyphFg, fontWeight = FontWeight.Bold, fontSize = 15.sp)
            }
            Column(modifier = Modifier.weight(1f)) {
                Text(title, fontWeight = FontWeight.Bold, fontSize = 13.5.sp, color = if (enabled) Ink else Subtle, maxLines = 1)
                Text(subtitle, fontSize = 11.5.sp, color = Muted, maxLines = 1)
            }
        }
    }
}

@Composable
private fun PartnerControlCard(
    partnerInput: String,
    onInputChange: (String) -> Unit,
    onPasteTicket: () -> Unit,
    onShowGuide: () -> Unit,
    busy: Boolean,
    clientMessage: String,
    clientError: Boolean,
    onConnect: () -> Unit,
    onWatch: () -> Unit,
    onSendFile: () -> Unit,
    onOpenSettings: () -> Unit,
    onPing: () -> Unit
) {
    GlassSurfaceCard {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.Top
        ) {
            Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                Text("远控伙伴设备", style = MaterialTheme.typography.titleLarge, color = Ink)
                Text("输入曾连接的十位设备 ID，或粘贴连接凭据。", style = MaterialTheme.typography.bodySmall, color = Muted)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                GlassPill(text = "粘贴", onClick = onPasteTicket)
                GlassPill(text = "如何获取?", onClick = onShowGuide)
            }
        }

        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            modifier = Modifier.fillMaxWidth()
        ) {
            GlassInputBox(
                value = partnerInput,
                onValueChange = onInputChange,
                placeholder = "输入十位设备 ID 或粘贴连接凭据",
                onDone = onConnect,
                modifier = Modifier.weight(1f)
            )
            GlassCtaButton(
                text = "连接",
                enabled = !busy,
                onClick = onConnect
            )
        }

        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
            GlassActionTile(
                title = "文件传输",
                subtitle = "跨端校验直传",
                glyph = "传",
                glyphBg = Color(0xFFE0F5EC),
                glyphFg = Emerald,
                enabled = !busy,
                onClick = onSendFile,
                modifier = Modifier.weight(1f)
            )
            GlassActionTile(
                title = "观看模式",
                subtitle = "仅看实时画面",
                glyph = "看",
                glyphBg = Color(0xFFE1EFFF),
                glyphFg = Accent,
                enabled = !busy,
                onClick = onWatch,
                modifier = Modifier.weight(1f)
            )
        }

        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
            GlassActionTile(
                title = "连接设置",
                subtitle = "配置接收目录",
                glyph = "设",
                glyphBg = Color(0xFFECE9FF),
                glyphFg = Color(0xFF5643B2),
                enabled = true,
                onClick = onOpenSettings,
                modifier = Modifier.weight(1f)
            )
            GlassActionTile(
                title = "测试延迟",
                subtitle = "检测链路往返",
                glyph = "测",
                glyphBg = Color(0xFFFFF2DE),
                glyphFg = Color(0xFFA56210),
                enabled = !busy,
                onClick = onPing,
                modifier = Modifier.weight(1f)
            )
        }

        GlassWell(modifier = Modifier.fillMaxWidth()) {
            Text(
                text = clientMessage,
                fontSize = 13.sp,
                fontWeight = FontWeight.Medium,
                color = if (clientError) Danger else Muted
            )
        }
    }
}

@Composable
private fun LocalHostCard(
    deviceName: String,
    formattedId: String,
    rawDeviceId: String?,
    localCode: String,
    revealCode: Boolean,
    onToggleReveal: () -> Unit,
    onCodeEdit: (String) -> Unit,
    onRefreshCode: () -> Unit,
    onCopyId: () -> Unit,
    onCopyCode: () -> Unit,
    hasLongCode: Boolean,
    onEditLong: () -> Unit,
    onClearLong: () -> Unit,
    onViewTicket: () -> Unit,
    onShareTicket: () -> Unit,
    onCopyTicket: () -> Unit,
    wantControl: Boolean,
    accessibilityEnabled: Boolean,
    onToggleControl: (Boolean) -> Unit,
    onOpenAccessibility: () -> Unit,
    onOpenIme: () -> Unit,
    captureActive: Boolean,
    hostOnline: Boolean,
    busy: Boolean,
    onStartHost: () -> Unit,
    onStopHost: () -> Unit,
    statusMessage: String,
    statusError: Boolean
) {
    GlassSurfaceCard {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text("本机连接授权", style = MaterialTheme.typography.titleLarge, color = Ink)
                Text("$deviceName · 开放后允许 Windows 或 Android 伙伴安全接入。", style = MaterialTheme.typography.bodySmall, color = Muted)
            }
        }

        // Device ID Well
        GlassWell(modifier = Modifier.fillMaxWidth()) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Text("本机设备 ID", fontSize = 12.5.sp, fontWeight = FontWeight.Bold, color = Muted)
                GlassPill(text = "复制", enabled = rawDeviceId != null, onClick = onCopyId)
            }
            Spacer(Modifier.height(4.dp))
            Text(formattedId, fontSize = 22.sp, fontWeight = FontWeight.Bold, color = Ink)
        }

        // Temporary Verification Code Well
        GlassWell(modifier = Modifier.fillMaxWidth()) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Text("临时验证码", fontSize = 12.5.sp, fontWeight = FontWeight.Bold, color = Muted)
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    GlassPill(text = if (revealCode) "隐藏" else "显示", onClick = onToggleReveal)
                    GlassPill(text = "刷新", enabled = !captureActive && !busy, onClick = onRefreshCode)
                    GlassPill(text = "复制", enabled = Network.validCode(localCode), onClick = onCopyCode)
                }
            }
            Spacer(Modifier.height(6.dp))
            if (revealCode && !captureActive) {
                GlassInputBox(
                    value = localCode,
                    onValueChange = onCodeEdit,
                    placeholder = "6 至 32 位字母或数字",
                    modifier = Modifier.fillMaxWidth()
                )
            } else {
                Text(
                    text = if (revealCode) localCode else "•".repeat(localCode.length.coerceAtLeast(8)),
                    fontSize = 21.sp,
                    fontWeight = FontWeight.Bold,
                    color = if (revealCode) Accent else Muted
                )
            }
        }

        // Long Verification Code Strip
        GlassWell(tinted = true, modifier = Modifier.fillMaxWidth()) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text("长期验证码", fontWeight = FontWeight.Bold, fontSize = 13.5.sp, color = Ink)
                    Text(
                        if (hasLongCode) "已启用 Argon2id 长期口令" else "未设置（仅接受临时验证码）",
                        fontSize = 12.sp,
                        color = if (hasLongCode) Emerald else Muted
                    )
                }
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                    GlassPill(
                        text = if (hasLongCode) "修改" else "设置",
                        enabled = !captureActive && !busy,
                        onClick = onEditLong
                    )
                    if (hasLongCode) {
                        GlassPill(
                            text = "关闭",
                            enabled = !captureActive && !busy,
                            onClick = onClearLong
                        )
                    }
                    GlassPill(
                        text = "票据",
                        enabled = hostOnline,
                        onClick = onViewTicket
                    )
                }
            }
        }

        // Allow Remote Input Switch
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(vertical = 2.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            Column(modifier = Modifier.weight(1f).padding(end = 10.dp)) {
                Text("允许对方操作本机", fontWeight = FontWeight.Bold, fontSize = 14.sp, color = Ink)
                Text(
                    if (accessibilityEnabled) "关闭时仅共享画面，不响应远端触控与按键。"
                    else "开启系统无障碍服务后，即可授权远端操控手机。",
                    fontSize = 12.sp,
                    color = Muted
                )
            }
            Switch(
                checked = wantControl,
                enabled = !busy,
                onCheckedChange = onToggleControl,
                colors = SwitchDefaults.colors(
                    checkedThumbColor = Color.White,
                    checkedTrackColor = Accent,
                    uncheckedThumbColor = Color.White,
                    uncheckedTrackColor = Color(0x5594A3B8)
                )
            )
        }

        if (!accessibilityEnabled) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                GlassPill(
                    text = "开启无障碍控制服务",
                    modifier = Modifier.weight(1f).height(36.dp),
                    onClick = onOpenAccessibility
                )
                GlassPill(
                    text = "启用远程输入法",
                    modifier = Modifier.weight(1f).height(36.dp),
                    onClick = onOpenIme
                )
            }
        }

        if (captureActive) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                GlassCtaButton(
                    text = "停止连接",
                    danger = true,
                    enabled = !busy,
                    onClick = onStopHost,
                    modifier = Modifier.weight(1f)
                )
                if (hostOnline) {
                    GlassCtaButton(
                        text = "复制凭据",
                        onClick = onCopyTicket,
                        modifier = Modifier.weight(1f)
                    )
                    GlassPill(
                        text = "分享",
                        modifier = Modifier.height(44.dp),
                        onClick = onShareTicket
                    )
                }
            }
        } else {
            GlassCtaButton(
                text = "允许连接本机",
                enabled = !busy,
                onClick = onStartHost,
                modifier = Modifier.fillMaxWidth()
            )
        }

        Text(
            text = statusMessage,
            fontSize = 12.5.sp,
            fontWeight = FontWeight.Medium,
            color = if (statusError) Danger else if (hostOnline) Emerald else Muted
        )
    }
}

@Composable
private fun RecentConnectionsCard(
    entries: List<RecentEntry>,
    onlineMap: Map<String, Boolean>,
    busy: Boolean,
    onQuickReconnect: (RecentEntry) -> Unit,
    onOpenMenu: (RecentEntry) -> Unit
) {
    GlassSurfaceCard {
        Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
            val onlineCount = entries.count { onlineMap[it.peer] == true }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("最近连接", style = MaterialTheme.typography.titleLarge, color = Ink)
                if (onlineCount > 0) {
                    Box(
                        modifier = Modifier
                            .clip(RoundedCornerShape(10.dp))
                            .background(Color(0xFF10B981))
                            .padding(horizontal = 8.dp, vertical = 3.dp)
                    ) {
                        Text("● $onlineCount 台在线", color = Color.White, fontWeight = FontWeight.Bold, fontSize = 11.sp)
                    }
                }
            }
            Text("点击重连即可快速接入，点按更多可发送文件或清除已保存的长期验证码。", style = MaterialTheme.typography.bodySmall, color = Muted)
        }

        if (entries.isEmpty()) {
            GlassWell(modifier = Modifier.fillMaxWidth()) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(vertical = 16.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(6.dp)
                ) {
                    Box(
                        modifier = Modifier
                            .size(44.dp)
                            .clip(RoundedCornerShape(14.dp))
                            .background(Color(0xFFE3F0FF))
                            .border(1.dp, Color.White, RoundedCornerShape(14.dp)),
                        contentAlignment = Alignment.Center
                    ) {
                        Text("端", color = Accent, fontWeight = FontWeight.Bold, fontSize = 16.sp)
                    }
                    Text("暂无最近连接设备", fontWeight = FontWeight.Bold, fontSize = 14.sp, color = Ink)
                    Text("首次连接 Windows 或 Android 设备成功后，记录会自动保存在这里。", fontSize = 12.sp, color = Muted)
                }
            }
        } else {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                entries.forEach { entry ->
                    val isOnline = onlineMap[entry.peer] == true
                    val known = onlineMap.containsKey(entry.peer)
                    GlassWell(
                        modifier = Modifier
                            .fillMaxWidth()
                            .border(
                                width = if (isOnline) 2.dp else 0.dp,
                                color = if (isOnline) Color(0xFF10B981) else Color.Transparent,
                                shape = RoundedCornerShape(18.dp)
                            )
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween
                        ) {
                            Column(
                                modifier = Modifier
                                    .weight(1f)
                                    .clickable(enabled = !busy) { onQuickReconnect(entry) }
                                    .padding(end = 8.dp)
                            ) {
                                Text(
                                    entry.displayName(),
                                    fontWeight = FontWeight.Bold,
                                    fontSize = 14.5.sp,
                                    color = Ink,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis
                                )
                                val modeText = if (entry.watch) "观看模式" else "远程控制"
                                val rememberedText = if (entry.hasRememberedCode) " · 已记住长期码" else ""
                                Text(
                                    "${entry.formattedNumber()} · ${entry.formattedTime()} · $modeText$rememberedText",
                                    fontSize = 12.sp,
                                    color = Muted,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis
                                )
                            }
                            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                                Box(
                                    modifier = Modifier
                                        .clip(RoundedCornerShape(10.dp))
                                        .background(if (isOnline) Color(0xFF10B981) else Color(0xFFE8EEF7))
                                        .padding(horizontal = 8.dp, vertical = 4.dp)
                                ) {
                                    Text(
                                        if (isOnline) "● 在线" else if (known) "○ 离线" else "○ 检测中",
                                        color = if (isOnline) Color.White else Muted,
                                        fontWeight = FontWeight.Bold,
                                        fontSize = 11.sp
                                    )
                                }
                                GlassPill(text = "重连", enabled = !busy, onClick = { onQuickReconnect(entry) })
                                GlassPill(text = "···", onClick = { onOpenMenu(entry) })
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun SecurityStatusCard(
    receiveEnabled: Boolean,
    hasLongCode: Boolean,
    clientMessage: String,
    clientError: Boolean,
    onCopyTicket: () -> Unit,
    onOpenSettings: () -> Unit
) {
    GlassSurfaceCard {
        Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
            Text("连接与安全状态", style = MaterialTheme.typography.titleLarge, color = Ink)
            Text("端到端 QUIC 传输、SPAKE2 双向验证与 Android Keystore 硬件密钥保护。", style = MaterialTheme.typography.bodySmall, color = Muted)
        }

        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
            GlassWell(modifier = Modifier.weight(1f)) {
                Text("会话保护", fontSize = 12.sp, color = Muted)
                Spacer(Modifier.height(3.dp))
                Text("全程端到端加密", fontSize = 13.5.sp, fontWeight = FontWeight.Bold, color = Emerald)
            }
            GlassWell(modifier = Modifier.weight(1f)) {
                Text("文件传输", fontSize = 12.sp, color = Muted)
                Spacer(Modifier.height(3.dp))
                Text(
                    if (receiveEnabled) "已开启目录接收" else "接收已关闭",
                    fontSize = 13.5.sp,
                    fontWeight = FontWeight.Bold,
                    color = if (receiveEnabled) Emerald else Muted
                )
            }
        }

        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
            GlassWell(modifier = Modifier.weight(1f)) {
                Text("认证方式", fontSize = 12.sp, color = Muted)
                Spacer(Modifier.height(3.dp))
                Text(
                    if (hasLongCode) "临时码 · 长期码" else "临时验证码",
                    fontSize = 13.5.sp,
                    fontWeight = FontWeight.Bold,
                    color = Accent
                )
            }
            GlassWell(modifier = Modifier.weight(1f)) {
                Text("跨端架构", fontSize = 12.sp, color = Muted)
                Spacer(Modifier.height(3.dp))
                Text("Windows · Android", fontSize = 13.5.sp, fontWeight = FontWeight.Bold, color = Accent)
            }
        }

        GlassWell(modifier = Modifier.fillMaxWidth()) {
            Text(
                text = clientMessage,
                fontSize = 13.sp,
                fontWeight = FontWeight.Medium,
                color = if (clientError) Danger else Ink
            )
        }

        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
            GlassPill(
                text = "本机连接凭据",
                modifier = Modifier.weight(1f).height(40.dp),
                onClick = onCopyTicket
            )
            GlassPill(
                text = "连接设置",
                modifier = Modifier.weight(1f).height(40.dp),
                onClick = onOpenSettings
            )
        }
    }
}

@Composable
private fun GlassModalContainer(
    title: String,
    onDismiss: () -> Unit,
    content: @Composable ColumnScope.() -> Unit
) {
    Dialog(onDismissRequest = onDismiss) {
        val shape = RoundedCornerShape(26.dp)
        Surface(
            shape = shape,
            color = Color(0xF5F8FBFF),
            border = BorderStroke(1.dp, Color.White),
            shadowElevation = 20.dp,
            modifier = Modifier.fillMaxWidth()
        ) {
            Column(modifier = Modifier.padding(22.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Text(title, style = MaterialTheme.typography.titleLarge, color = Ink)
                    Box(
                        modifier = Modifier
                            .size(30.dp)
                            .clip(CircleShape)
                            .background(Color.White)
                            .border(1.dp, Color(0xFFD6E0EE), CircleShape)
                            .clickable { onDismiss() },
                        contentAlignment = Alignment.Center
                    ) {
                        Text("×", fontSize = 16.sp, fontWeight = FontWeight.Bold, color = Muted)
                    }
                }
                Spacer(Modifier.height(12.dp))
                content()
            }
        }
    }
}

@Composable
private fun PartnerAuthGlassDialog(
    prompt: PendingAuthPrompt,
    onDismiss: () -> Unit,
    onConfirm: (String, Boolean) -> Unit
) {
    var code by remember(prompt) { mutableStateOf("") }
    var useLong by remember(prompt) { mutableStateOf(false) }

    GlassModalContainer(title = "验证对方设备", onDismiss = onDismiss) {
        Text(
            text = prompt.errorHint ?: "请输入伙伴设备（Windows 或 Android）提供的验证码。",
            color = if (prompt.errorHint != null) Danger else Muted,
            style = MaterialTheme.typography.bodyMedium
        )
        Spacer(Modifier.height(12.dp))
        GlassInputBox(
            value = code,
            onValueChange = { code = it.take(32) },
            placeholder = if (useLong) "输入 8 至 32 位长期验证码" else "输入 6 至 32 位临时验证码",
            masked = true,
            onDone = { onConfirm(code, useLong) },
            modifier = Modifier.fillMaxWidth()
        )
        Spacer(Modifier.height(10.dp))
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text("使用长期验证码", fontWeight = FontWeight.Bold, fontSize = 13.5.sp, color = Ink)
                if (prompt.remembersLongCode) {
                    Text("连接成功后由 Android Keystore 加密记住", fontSize = 11.5.sp, color = Subtle)
                }
            }
            Switch(
                checked = useLong,
                onCheckedChange = { useLong = it },
                colors = SwitchDefaults.colors(checkedThumbColor = Color.White, checkedTrackColor = Accent)
            )
        }
        Spacer(Modifier.height(16.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
            GlassCtaButton(
                text = "继续连接",
                modifier = Modifier.weight(1f),
                onClick = { onConfirm(code, useLong) }
            )
            GlassPill(
                text = "取消",
                modifier = Modifier.weight(1f).height(44.dp),
                onClick = onDismiss
            )
        }
    }
}

@Composable
private fun EditLongCodeGlassDialog(
    onDismiss: () -> Unit,
    onSave: (String) -> Unit
) {
    var first by remember { mutableStateOf("") }
    var second by remember { mutableStateOf("") }
    var errorText by remember { mutableStateOf<String?>(null) }

    GlassModalContainer(title = "设置长期验证码", onDismiss = onDismiss) {
        Text(
            text = errorText ?: "输入 8 至 32 位英文字母或数字，将以 Argon2id 派生并加密存储。",
            color = if (errorText != null) Danger else Muted,
            style = MaterialTheme.typography.bodyMedium
        )
        Spacer(Modifier.height(12.dp))
        Text("新长期验证码", fontSize = 12.5.sp, fontWeight = FontWeight.Bold, color = Ink)
        Spacer(Modifier.height(5.dp))
        GlassInputBox(
            value = first,
            onValueChange = { first = it.take(32); errorText = null },
            placeholder = "8 至 32 位字母或数字",
            masked = true,
            modifier = Modifier.fillMaxWidth()
        )
        Spacer(Modifier.height(10.dp))
        Text("再次输入确认", fontSize = 12.5.sp, fontWeight = FontWeight.Bold, color = Ink)
        Spacer(Modifier.height(5.dp))
        GlassInputBox(
            value = second,
            onValueChange = { second = it.take(32); errorText = null },
            placeholder = "再次输入相同验证码",
            masked = true,
            modifier = Modifier.fillMaxWidth()
        )
        Spacer(Modifier.height(18.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
            GlassCtaButton(
                text = "保存设置",
                modifier = Modifier.weight(1f),
                onClick = {
                    if (!Network.validLongCode(first)) {
                        errorText = "长期验证码需为 8 至 32 位英文字母或数字。"
                    } else if (first != second) {
                        errorText = "两次输入的验证码不一致，请核对。"
                    } else {
                        onSave(first)
                    }
                }
            )
            GlassPill(
                text = "取消",
                modifier = Modifier.weight(1f).height(44.dp),
                onClick = onDismiss
            )
        }
    }
}
