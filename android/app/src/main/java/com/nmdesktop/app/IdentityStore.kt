package com.nmdesktop.app

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import java.io.File
import java.security.KeyStore
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

object IdentityStore {
    private const val ALIAS = "nm-desktop-identity-v1"

    @Synchronized fun loadOrCreate(context: Context): ByteArray {
        val file = AtomicFile(File(context.filesDir, "identity-v1.bin"))
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        if (file.baseFile.exists() || File(context.filesDir, "identity-v1.bin.bak").exists()) {
            val key = store.getKey(ALIAS, null) as? SecretKey ?: error("设备密钥不存在，无法解密身份")
            val blob = file.readFully()
            require(blob.size in 29..1024 && blob[0].toInt() == 1) { "身份文件损坏" }
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, blob.copyOfRange(1, 13)))
            return cipher.doFinal(blob, 13, blob.size - 13).also { require(it.size == 32) { "身份密钥长度无效" } }
        }
        val key = (store.getKey(ALIAS, null) as? SecretKey) ?: KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
            init(KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build())
            generateKey()
        }
        val identity = ByteArray(32).also { SecureRandom().nextBytes(it) }
        try {
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.ENCRYPT_MODE, key)
            require(cipher.iv.size == 12) { "不支持的加密参数" }
            val blob = byteArrayOf(1) + cipher.iv + cipher.doFinal(identity)
            val output = file.startWrite()
            try { output.write(blob); file.finishWrite(output) }
            catch (e: Exception) { file.failWrite(output); throw e }
            return identity
        } catch (e: Exception) { identity.fill(0); throw e }
    }
}
