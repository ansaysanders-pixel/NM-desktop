package com.nmdesktop.app

import android.app.ActivityManager
import android.content.Context
import android.os.Build
import android.provider.Settings
import java.math.BigInteger
import java.security.MessageDigest
import java.util.Locale

internal object DeviceNumber {
    fun read(context: Context): String {
        val memory = ActivityManager.MemoryInfo()
        context.getSystemService(ActivityManager::class.java).getMemoryInfo(memory)
        val chipset = if (Build.VERSION.SDK_INT >= 31) Build.SOC_MODEL else Build.HARDWARE
        val appScopedDevice = Settings.Secure.getString(context.contentResolver, Settings.Secure.ANDROID_ID).orEmpty()
        val inputs = listOf("NMdesk/device-number/android/v1", chipset, Build.MODEL, memory.totalMem.toString(), appScopedDevice)
        val hash = MessageDigest.getInstance("SHA-256").digest(inputs.joinToString("\u0000").toByteArray(Charsets.UTF_8))
        val number = BigInteger(1, hash).mod(BigInteger.valueOf(9_000_000_000L)).toLong() + 1_000_000_000L
        return String.format(Locale.ROOT, "%010d", number)
    }
}
