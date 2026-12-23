package com.nmdesktop.app

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import java.io.DataInputStream
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

internal object LongCodeStore {
    private const val alias = "nm-desktop-long-code-v1"
    private const val filename = "long-code-v1.bin"

    private fun file(context: Context) = AtomicFile(File(context.filesDir, filename))
    private fun keyStore() = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }

    fun exists(context: Context): Boolean =
        file(context).baseFile.exists() || File(context.filesDir, "$filename.bak").exists()

    fun read(context: Context): ByteArray {
        if (!exists(context)) return ByteArray(0)
        val key = keyStore().getKey(alias, null) as? SecretKey ?: error("长期验证码密钥不可用")
        val input = ByteArray(77)
        DataInputStream(file(context).openRead()).use {
            it.readFully(input)
            require(it.read() == -1 && input[0].toInt() == 1) { "长期验证码文件损坏" }
        }
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, input.copyOfRange(1, 13)))
        return cipher.doFinal(input, 13, input.size - 13).also { require(it.size == 48) }
    }

    fun save(context: Context, credential: ByteArray) {
        require(credential.size == 48)
        val key = (keyStore().getKey(alias, null) as? SecretKey)
            ?: KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
                init(KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build())
                generateKey()
            }
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, key)
        require(cipher.iv.size == 12)
        val payload = byteArrayOf(1) + cipher.iv + cipher.doFinal(credential)
        val destination = file(context)
        val stream = destination.startWrite()
        try {
            stream.write(payload)
            destination.finishWrite(stream)
        } catch (e: Exception) {
            destination.failWrite(stream)
            throw e
        }
    }

    fun clear(context: Context) {
        file(context).delete()
        check(!exists(context))
    }
}
