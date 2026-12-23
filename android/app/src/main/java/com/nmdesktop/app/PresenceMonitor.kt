package com.nmdesktop.app

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

/// Periodically probes recently connected partners for liveness using only the
/// QUIC/ALPN handshake (no authentication, no control privileges).
object PresenceMonitor {
    private val mutableOnline = MutableStateFlow<Map<String, Boolean>>(emptyMap())
    val online = mutableOnline.asStateFlow()
    private var job: Job? = null

    fun start(scope: CoroutineScope) {
        if (job?.isActive == true) return
        job = scope.launch(Dispatchers.Default) {
            while (isActive) {
                refresh()
                delay(25_000)
            }
        }
    }

    fun refresh() {
        val entries = RecentConnectionsStore.entries.value
        val tickets = entries.mapNotNull { it.ticket }
        if (tickets.isEmpty()) {
            if (mutableOnline.value.isNotEmpty()) mutableOnline.value = emptyMap()
            return
        }
        val raw = runCatching { NativeCore.probeTickets(tickets.joinToString("\n")) }.getOrNull() ?: return
        if (!raw.startsWith("ok:")) return
        val flags = raw.removePrefix("ok:").split("|")
        val updated = mutableOnline.value.toMutableMap()
        entries.forEachIndexed { index, entry ->
            if (index < flags.size) updated[entry.peer] = flags[index] == "1"
        }
        mutableOnline.value = updated
    }
}
