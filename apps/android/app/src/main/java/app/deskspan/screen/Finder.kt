package app.deskspan.screen

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import java.io.IOException
import java.net.Inet4Address
import java.net.InetSocketAddress
import java.net.Socket
import java.util.concurrent.Executor
import kotlin.coroutines.resume

/** Without the " (2)" the network adds when a name was still in use. */
fun shownName(name: String) = name.replace(Regex(""" \(\d+\)$"""), "")

/** DeskSpan computers sharing on this network, and the one on the USB cable. */
class Finder(context: Context, private val scope: CoroutineScope) {
    private val nsd = context.getSystemService(NsdManager::class.java)
    private val main = Executor { scope.launch(Dispatchers.Main) { it.run() } }
    private var listener: NsdManager.DiscoveryListener? = null
    private var watching: Job? = null

    val computers = mutableStateListOf<NsdServiceInfo>()
    var cable by mutableStateOf<Address?>(null)
        private set

    fun start() {
        if (listener != null) return
        val l = object : NsdManager.DiscoveryListener {
            override fun onServiceFound(s: NsdServiceInfo) = main.execute {
                if (computers.none { it.serviceName == s.serviceName }) computers.add(s)
            }
            override fun onServiceLost(s: NsdServiceInfo) = main.execute { computers.removeAll { it.serviceName == s.serviceName } }
            override fun onStartDiscoveryFailed(type: String, code: Int) {
                Log.w(TAG, "cannot look for computers: $code")
            }
            override fun onStopDiscoveryFailed(type: String, code: Int) = Unit
            override fun onDiscoveryStarted(type: String) = Unit
            override fun onDiscoveryStopped(type: String) = Unit
        }
        listener = l
        nsd.discoverServices("_deskspan._tcp", NsdManager.PROTOCOL_DNS_SD, l)
        watching = scope.launch {
            // adb gives no sign here when it forwards the port: just try it.
            while (isActive) {
                val a = Address("127.0.0.1", Address.DEFAULT_PORT)
                cable = if (answers(a)) a else null
                delay(2000)
            }
        }
    }

    fun stop() {
        listener?.let { nsd.stopServiceDiscovery(it) }
        listener = null
        watching?.cancel()
        watching = null
        computers.clear()
    }

    private suspend fun answers(a: Address) = withContext(Dispatchers.IO) {
        try {
            Socket().use { it.connect(InetSocketAddress(a.host, a.port), 500) }
            true
        } catch (_: IOException) {
            false
        }
    }

    /** Where a found computer is. Null when it doesn't say. */
    @Suppress("DEPRECATION") // resolveService and host: the only way before Android 14.
    suspend fun resolve(s: NsdServiceInfo): Address? = suspendCancellableCoroutine { k ->
        nsd.resolveService(
            s,
            object : NsdManager.ResolveListener {
                override fun onServiceResolved(r: NsdServiceInfo) {
                    val all = if (Build.VERSION.SDK_INT >= 34) r.hostAddresses else listOfNotNull(r.host)
                    val ip = all.firstOrNull { it is Inet4Address } ?: all.firstOrNull()
                    if (k.isActive) k.resume(ip?.hostAddress?.let { Address(it.substringBefore('%'), r.port) })
                }
                override fun onResolveFailed(info: NsdServiceInfo, code: Int) {
                    Log.w(TAG, "cannot resolve ${info.serviceName}: $code")
                    if (k.isActive) k.resume(null)
                }
            },
        )
    }
}
