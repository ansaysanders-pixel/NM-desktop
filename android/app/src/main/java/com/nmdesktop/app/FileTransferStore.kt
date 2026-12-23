package com.nmdesktop.app

import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.MediaStore
import android.provider.OpenableColumns
import java.io.File
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow

data class ReceiveConfig(
    val enabled: Boolean = false,
    val treeUri: String? = null,
    val displayPath: String = "未选择接收目录（文件接收已关闭）"
)

data class PreparedSendFile(
    val fd: Int,
    val name: String,
    val size: Long
)

object FileTransferStore {
    private const val PREFS = "nm_desktop_prefs_v1"
    private const val KEY_RECEIVE_ENABLED = "receive_enabled"
    private const val KEY_RECEIVE_URI = "receive_tree_uri"
    private const val KEY_RECEIVE_LABEL = "receive_label"
    private const val KEY_ALLOW_CONTROL = "allow_control_pref"
    private const val MAX_FILE_BYTES = 1024L * 1024L * 1024L

    private val mutableConfig = MutableStateFlow(ReceiveConfig())
    val config = mutableConfig.asStateFlow()
    private var initialized = false

    @Synchronized
    fun init(context: Context) {
        if (initialized) return
        initialized = true
        val prefs = context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val enabled = prefs.getBoolean(KEY_RECEIVE_ENABLED, false)
        val uri = prefs.getString(KEY_RECEIVE_URI, null)
        val label = prefs.getString(KEY_RECEIVE_LABEL, null)
        mutableConfig.value = if (enabled) {
            ReceiveConfig(
                enabled = true,
                treeUri = uri,
                displayPath = label ?: "系统下载目录 (Download/NMDesktop)"
            )
        } else {
            ReceiveConfig()
        }
    }

    fun readAllowControlPref(context: Context): Boolean {
        val prefs = context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        return prefs.getBoolean(KEY_ALLOW_CONTROL, false)
    }

    fun saveAllowControlPref(context: Context, allowed: Boolean) {
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit().putBoolean(KEY_ALLOW_CONTROL, allowed).apply()
    }

    fun stagingDirectory(context: Context): File {
        val base = context.applicationContext.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS)
            ?: context.applicationContext.filesDir
        return File(base, "NMDesktopIncoming").apply { mkdirs() }
    }

    fun activeNativeReceiveDir(context: Context): String {
        init(context)
        return if (mutableConfig.value.enabled) stagingDirectory(context).absolutePath else ""
    }

    fun enableSystemDownloads(context: Context) {
        val label = "系统下载目录 (Download/NMDesktop)"
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putBoolean(KEY_RECEIVE_ENABLED, true)
            .remove(KEY_RECEIVE_URI)
            .putString(KEY_RECEIVE_LABEL, label)
            .apply()
        mutableConfig.value = ReceiveConfig(enabled = true, treeUri = null, displayPath = label)
        NativeCore.setReceiveDir(stagingDirectory(context).absolutePath)
    }

    fun enableCustomTree(context: Context, treeUri: Uri) {
        runCatching {
            val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
            context.applicationContext.contentResolver.takePersistableUriPermission(treeUri, flags)
        }
        val docId = runCatching { DocumentsContract.getTreeDocumentId(treeUri) }.getOrNull()
        val folderName = docId?.substringAfterLast(':')?.substringAfterLast('/')?.takeIf { it.isNotBlank() }
            ?: treeUri.lastPathSegment ?: "已授权目录"
        val label = "自定义目录：$folderName"
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putBoolean(KEY_RECEIVE_ENABLED, true)
            .putString(KEY_RECEIVE_URI, treeUri.toString())
            .putString(KEY_RECEIVE_LABEL, label)
            .apply()
        mutableConfig.value = ReceiveConfig(enabled = true, treeUri = treeUri.toString(), displayPath = label)
        NativeCore.setReceiveDir(stagingDirectory(context).absolutePath)
    }

    fun disableReceive(context: Context) {
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putBoolean(KEY_RECEIVE_ENABLED, false)
            .remove(KEY_RECEIVE_URI)
            .remove(KEY_RECEIVE_LABEL)
            .apply()
        mutableConfig.value = ReceiveConfig()
        NativeCore.setReceiveDir("")
    }

    fun exportReceivedFile(context: Context, fileName: String): String {
        val staged = File(stagingDirectory(context), fileName)
        if (!staged.isFile) return fileName
        val current = mutableConfig.value
        val customTree = current.treeUri?.let { runCatching { Uri.parse(it) }.getOrNull() }
        if (customTree != null) {
            val exported = runCatching {
                val resolver = context.applicationContext.contentResolver
                val parentDocUri = DocumentsContract.buildDocumentUriUsingTree(
                    customTree,
                    DocumentsContract.getTreeDocumentId(customTree)
                )
                val destUri = DocumentsContract.createDocument(resolver, parentDocUri, "application/octet-stream", fileName)
                    ?: error("无法创建目标文件")
                resolver.openOutputStream(destUri)?.use { out ->
                    staged.inputStream().use { input -> input.copyTo(out, 64 * 1024) }
                } ?: error("无法写入目标目录")
                true
            }.getOrDefault(false)
            if (exported) {
                // Keep a zero-byte marker or remove staged? If we remove staged, duplicate names in SAF get handled by SAF;
                // keeping staged off saves space while MediaStore/SAF holds the real user file!
                runCatching { staged.delete() }
                return "$fileName（已保存至选定目录）"
            }
        }
        if (Build.VERSION.SDK_INT >= 29) {
            val exported = runCatching {
                val resolver = context.applicationContext.contentResolver
                val values = ContentValues().apply {
                    put(MediaStore.Downloads.DISPLAY_NAME, fileName)
                    put(MediaStore.Downloads.MIME_TYPE, "application/octet-stream")
                    put(MediaStore.Downloads.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS + "/NMDesktop")
                    put(MediaStore.Downloads.IS_PENDING, 1)
                }
                val itemUri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
                    ?: error("无法写入下载目录")
                resolver.openOutputStream(itemUri)?.use { out ->
                    staged.inputStream().use { input -> input.copyTo(out, 64 * 1024) }
                } ?: error("无法写入文件流")
                values.clear()
                values.put(MediaStore.Downloads.IS_PENDING, 0)
                resolver.update(itemUri, values, null, null)
                true
            }.getOrDefault(false)
            if (exported) {
                runCatching { staged.delete() }
                return "$fileName（已保存至 Download/NMDesktop）"
            }
        } else {
            val exported = runCatching {
                @Suppress("DEPRECATION")
                val dir = File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS), "NMDesktop")
                dir.mkdirs()
                val target = File(dir, fileName)
                if (!target.exists()) {
                    staged.copyTo(target, overwrite = false)
                    staged.delete()
                    true
                } else false
            }.getOrDefault(false)
            if (exported) return "$fileName（已保存至 Download/NMDesktop）"
        }
        return "$fileName（已保存至应用下载目录）"
    }

    fun isApkName(name: String): Boolean {
        val lower = name.lowercase()
        return lower.endsWith(".apk") || lower.endsWith(".apks") || lower.endsWith(".xapk")
    }

    /**
     * Publish a received APK into MediaStore and hand it to the system
     * installer. Requires Android 10 (API 29) or newer; older releases keep the
     * regular export path so the user can install manually.
     */
    fun installStagedApk(context: Context, fileName: String): Boolean {
        if (Build.VERSION.SDK_INT < 29 || !isApkName(fileName)) return false
        if (fileName.contains('/') || fileName.contains('\\') || fileName == ".." || fileName.contains("..\\")) return false
        val staged = File(stagingDirectory(context), fileName)
        if (!staged.isFile) return false
        return runCatching {
            val resolver = context.applicationContext.contentResolver
            val values = ContentValues().apply {
                put(MediaStore.Downloads.DISPLAY_NAME, fileName)
                put(MediaStore.Downloads.MIME_TYPE, "application/vnd.android.package-archive")
                put(MediaStore.Downloads.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS + "/NMDesktop")
                put(MediaStore.Downloads.IS_PENDING, 1)
            }
            val itemUri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
                ?: error("无法写入下载目录")
            resolver.openOutputStream(itemUri)?.use { out ->
                staged.inputStream().use { input -> input.copyTo(out, 64 * 1024) }
            } ?: error("无法写入 APK")
            values.clear()
            values.put(MediaStore.Downloads.IS_PENDING, 0)
            resolver.update(itemUri, values, null, null)
            val intent = Intent(Intent.ACTION_VIEW).apply {
                setDataAndType(itemUri, "application/vnd.android.package-archive")
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            context.applicationContext.startActivity(intent)
            runCatching { staged.delete() }
            true
        }.getOrDefault(false)
    }

    fun prepareSendFile(context: Context, uri: Uri): Result<PreparedSendFile> = runCatching {
        val resolver = context.applicationContext.contentResolver
        var displayName: String? = null
        var queriedSize: Long = -1L
        resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { cursor ->
            if (cursor.moveToFirst()) {
                val nameIdx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                if (nameIdx >= 0 && !cursor.isNull(nameIdx)) displayName = cursor.getString(nameIdx)
                val sizeIdx = cursor.getColumnIndex(OpenableColumns.SIZE)
                if (sizeIdx >= 0 && !cursor.isNull(sizeIdx)) queriedSize = cursor.getLong(sizeIdx)
            }
        }
        val cleanName = sanitizeFileName(displayName ?: uri.lastPathSegment?.substringAfterLast('/') ?: "transfer.bin")
        require(cleanName.isNotEmpty() && cleanName.toByteArray(Charsets.UTF_8).size <= 240) { "文件名长度不受支持。" }
        val pfd = resolver.openFileDescriptor(uri, "r") ?: error("无法读取所选文件。")
        val actualSize = if (pfd.statSize >= 0) pfd.statSize else queriedSize
        if (actualSize < 0 || actualSize > MAX_FILE_BYTES) {
            pfd.close()
            error("请选择不超过 1 GiB 的常规文件。")
        }
        PreparedSendFile(fd = pfd.detachFd(), name = cleanName, size = actualSize)
    }

    private fun sanitizeFileName(raw: String): String {
        val trimmed = raw.trim().trimStart('.').trimEnd('.', ' ')
        val cleaned = buildString {
            for (c in trimmed) {
                if (c.isISOControl() || c in charArrayOf('/', '\\', ':', '*', '?', '"', '<', '>', '|')) {
                    append('_')
                } else if (c.isWhitespace()) {
                    append(' ')
                } else {
                    append(c)
                }
            }
        }.trim().trimStart('.').trimEnd('.', ' ')
        return cleaned.ifEmpty { "transfer.bin" }
    }
}
