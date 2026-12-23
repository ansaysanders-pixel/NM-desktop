package com.nmdesktop.app

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import android.util.Base64
import java.io.File
import java.security.KeyStore
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow

data class RecentEntry(
    val peer: String,
    val timeEpochMs: Long,
    val watch: Boolean,
    val number: String?,
    val name: String?,
    val ticket: String?,
    val protectedCode: ByteArray?
) {
    val hasRememberedCode: Boolean get() = protectedCode != null && protectedCode.isNotEmpty()

    fun displayName(): String =
        if (!name.isNullOrBlank()) name else "设备 ${peer.take(12)}…"

    fun formattedNumber(): String =
        if (number != null && number.length == 10) "${number.substring(0, 3)} ${number.substring(3, 6)} ${number.substring(6)}"
        else number ?: "未上报编号"

    fun formattedTime(): String = runCatching {
        DateTimeFormatter.ofPattern("MM-dd HH:mm")
            .withZone(ZoneId.systemDefault())
            .format(Instant.ofEpochMilli(timeEpochMs))
    }.getOrDefault("")
}

object RecentConnectionsStore {
    private const val LIMIT = 12
    private const val ALIAS = "nm-desktop-partner-long-v1"
    private const val FILENAME = "recent-connections-v1.txt"

    private val peerRegex = Regex("^[0-9a-f]{64}$")
    private val numberRegex = Regex("^[1-9][0-9]{6,9}$")
    private val ticketRegex = Regex("^[A-Za-z0-9]{1,8192}$")
    private val longCodeRegex = Regex("^[A-Za-z0-9]{8,32}$")

    private val mutableEntries = MutableStateFlow<List<RecentEntry>>(emptyList())
    val entries = mutableEntries.asStateFlow()
    private var loaded = false

    fun validPeer(value: String?): Boolean = value != null && peerRegex.matches(value)
    fun validNumber(value: String?): Boolean = value != null && numberRegex.matches(value)
    fun validTicket(value: String?): Boolean = value != null && ticketRegex.matches(value)

    private fun validName(value: String?): Boolean {
        if (value.isNullOrBlank()) return false
        if (value.toByteArray(Charsets.UTF_8).size > 255) return false
        return value.none { it.isISOControl() }
    }

    private fun file(context: Context) = AtomicFile(File(context.applicationContext.filesDir, FILENAME))

    @Synchronized
    fun ensureLoaded(context: Context) {
        if (loaded) return
        loaded = true
        val target = file(context)
        if (!target.baseFile.exists() && !File(context.applicationContext.filesDir, "$FILENAME.bak").exists()) {
            mutableEntries.value = emptyList()
            return
        }
        val list = mutableListOf<RecentEntry>()
        runCatching {
            val bytes = target.readFully()
            if (bytes.size > 128 * 1024) return@runCatching
            val lines = String(bytes, Charsets.UTF_8).lines()
            for (line in lines) {
                if (list.size >= LIMIT) break
                if (line.isBlank()) continue
                val fields = line.split('|')
                if (fields.size != 7) continue
                val peer = fields[0]
                if (!validPeer(peer) || list.any { it.peer == peer }) continue
                val timeMs = fields[1].toLongOrNull() ?: continue
                val watch = fields[2] == "1"
                val number = fields[3].takeIf { validNumber(it) }
                val decodedName = runCatching {
                    String(Base64.decode(fields[4], Base64.NO_WRAP), Charsets.UTF_8)
                }.getOrNull()?.takeIf { validName(it) }
                val ticket = fields[5].takeIf { validTicket(it) }
                val protectedBytes = if (fields[6].isNotEmpty() && fields[6].length <= 2048) {
                    runCatching { Base64.decode(fields[6], Base64.NO_WRAP) }.getOrNull()
                } else null
                list.add(RecentEntry(peer, timeMs, watch, number, decodedName, ticket, protectedBytes))
            }
        }
        mutableEntries.value = list
    }

    @Synchronized
    fun find(context: Context, peer: String): RecentEntry? {
        ensureLoaded(context)
        return mutableEntries.value.firstOrNull { it.peer == peer }
    }

    @Synchronized
    fun findByNumber(context: Context, rawNumber: String): Pair<RecentEntry?, Boolean> {
        ensureLoaded(context)
        val matches = mutableEntries.value.filter { it.number == rawNumber && it.ticket != null }
        return when {
            matches.isEmpty() -> Pair(null, false)
            matches.size > 1 -> Pair(null, true)
            else -> Pair(matches[0], false)
        }
    }

    private fun aad(peer: String): ByteArray =
        "NMDesktop partner v1 $peer".toByteArray(Charsets.UTF_8)

    private fun getOrCreateKey(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
            init(
                KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .build()
            )
            generateKey()
        }
    }

    private fun protectCode(peer: String, code: String): ByteArray? = runCatching {
        val key = getOrCreateKey()
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, key)
        cipher.updateAAD(aad(peer))
        require(cipher.iv.size == 12)
        val plain = code.toByteArray(Charsets.US_ASCII)
        try {
            byteArrayOf(1) + cipher.iv + cipher.doFinal(plain)
        } finally {
            plain.fill(0)
        }
    }.getOrNull()

    fun readCode(entry: RecentEntry?): String? {
        val blob = entry?.protectedCode ?: return null
        if (blob.size < 29 || blob[0].toInt() != 1) return null
        return runCatching {
            val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
            val key = store.getKey(ALIAS, null) as? SecretKey ?: return null
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, blob.copyOfRange(1, 13)))
            cipher.updateAAD(aad(entry.peer))
            val plain = cipher.doFinal(blob, 13, blob.size - 13)
            try {
                val text = String(plain, Charsets.US_ASCII)
                text.takeIf { longCodeRegex.matches(it) }
            } finally {
                plain.fill(0)
            }
        }.getOrNull()
    }

    @Synchronized
    fun record(
        context: Context,
        peer: String,
        ticket: String,
        number: String?,
        name: String?,
        watchOnly: Boolean,
        newLongCode: String?
    ): Boolean {
        ensureLoaded(context)
        if (!validPeer(peer) || !validTicket(ticket)) return false
        val current = mutableEntries.value.toMutableList()
        val existing = current.firstOrNull { it.peer == peer }
        if (existing != null) current.remove(existing)

        var protectedOk = true
        val protectedBlob = when {
            newLongCode != null -> protectCode(peer, newLongCode).also { if (it == null) protectedOk = false }
            else -> existing?.protectedCode
        }
        val cleanNumber = number?.takeIf { validNumber(it) } ?: existing?.number
        val cleanName = name?.takeIf { validName(it) } ?: existing?.name
        val updated = RecentEntry(
            peer = peer,
            timeEpochMs = System.currentTimeMillis(),
            watch = watchOnly,
            number = cleanNumber,
            name = cleanName,
            ticket = ticket,
            protectedCode = protectedBlob
        )
        current.add(0, updated)
        while (current.size > LIMIT) current.removeAt(current.lastIndex)
        val saved = saveList(context, current)
        if (saved) mutableEntries.value = current
        return saved && protectedOk
    }

    @Synchronized
    fun forgetCode(context: Context, peer: String): Boolean {
        ensureLoaded(context)
        val current = mutableEntries.value.toMutableList()
        val index = current.indexOfFirst { it.peer == peer }
        if (index < 0) return false
        current[index] = current[index].copy(protectedCode = null)
        val saved = saveList(context, current)
        if (saved) mutableEntries.value = current
        return saved
    }

    private fun saveList(context: Context, list: List<RecentEntry>): Boolean = runCatching {
        val sb = StringBuilder()
        for (entry in list) {
            val b64Name = Base64.encodeToString((entry.name ?: "").toByteArray(Charsets.UTF_8), Base64.NO_WRAP)
            val b64Code = entry.protectedCode?.let { Base64.encodeToString(it, Base64.NO_WRAP) } ?: ""
            sb.append(entry.peer).append('|')
                .append(entry.timeEpochMs).append('|')
                .append(if (entry.watch) "1" else "0").append('|')
                .append(entry.number ?: "").append('|')
                .append(b64Name).append('|')
                .append(entry.ticket ?: "").append('|')
                .append(b64Code).append('\n')
        }
        val target = file(context)
        val out = target.startWrite()
        try {
            out.write(sb.toString().toByteArray(Charsets.UTF_8))
            target.finishWrite(out)
        } catch (e: Exception) {
            target.failWrite(out)
            throw e
        }
    }.isSuccess
}
