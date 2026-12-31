// "This device is here": while the app is open, computers on the network can
// find it (NSD, "_deskspan-screen._tcp", or by trying addresses) and ask it to
// be their screen. One JSON line each way; packages/protocol.

package app.deskspan.screen

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.job
import kotlinx.coroutines.launch
import org.json.JSONException
import org.json.JSONObject
import java.io.IOException
import java.net.Inet4Address
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket

data class Invite(val host: String, val address: Address, val token: String)

sealed interface BeaconMessage {
    data object Who : BeaconMessage
    data class Ask(val host: String, val port: Int, val token: String) : BeaconMessage

    companion object {
        fun parse(line: String): BeaconMessage? = try {
            val o = JSONObject(line)
            when (o.optString("t")) {
                "who" -> Who
                "invite" -> {
                    val ask = Ask(o.getString("host").filter { !it.isISOControl() }.take(60), o.getInt("port"), o.getString("token"))
                    ask.takeIf { it.port in 1..65535 && it.token.isNotEmpty() }
                }
                else -> null
            }
        } catch (_: JSONException) {
            null
        }

        fun screen(name: String): JSONObject = JSONObject().put("t", "screen").put("name", name).put("kind", "android")
        fun coming(): JSONObject = JSONObject().put("t", "coming")
        fun no(): JSONObject = JSONObject().put("t", "no")

        /** A home or office network, or this device itself. */
        fun nearby(from: InetAddress?): String? =
            (from as? Inet4Address)?.takeIf { it.isSiteLocalAddress || it.isLinkLocalAddress || it.isLoopbackAddress }?.hostAddress
    }
}

class Beacon(context: Context, private val scope: CoroutineScope, private val name: String) {
    private val nsd = context.getSystemService(NsdManager::class.java)
    private var server: ServerSocket? = null
    private var listening: Job? = null
    private var registered: NsdManager.RegistrationListener? = null
    private var asking: Socket? = null

    /** Computers that were turned away, and until when they are ignored. */
    private val quiet = mutableMapOf<String, Long>()

    /** A computer asking; one at a time. */
    var invite by mutableStateOf<Invite?>(null)
        private set

    fun start() {
        if (listening != null) return
        listening = scope.launch(Dispatchers.IO) {
            val me = coroutineContext.job
            val s = try {
                ServerSocket(PORT)
            } catch (e: IOException) {
                Log.w(TAG, "cannot listen for computers: $e")
                launch(Dispatchers.Main) { if (listening === me) listening = null }
                return@launch
            }
            launch(Dispatchers.Main) {
                // Stopped while it was opening.
                if (listening !== me) shut(s) else opened(s)
            }
            while (true) {
                val c = try {
                    s.accept()
                } catch (_: IOException) {
                    break // stop() closed it
                }
                scope.launch(Dispatchers.IO) { serve(c) }
            }
        }
    }

    private fun opened(s: ServerSocket) {
        server = s
        val info = NsdServiceInfo().apply {
            serviceName = name
            serviceType = "_deskspan-screen._tcp"
            port = PORT
            setAttribute("name", name)
            setAttribute("kind", "android")
        }
        val l = object : NsdManager.RegistrationListener {
            override fun onRegistrationFailed(i: NsdServiceInfo, code: Int) {
                // Computers still find it by trying addresses.
                Log.w(TAG, "cannot announce this device: $code")
            }
            override fun onUnregistrationFailed(i: NsdServiceInfo, code: Int) = Unit
            override fun onServiceRegistered(i: NsdServiceInfo) = Unit
            override fun onServiceUnregistered(i: NsdServiceInfo) = Unit
        }
        registered = l
        nsd.registerService(info, NsdManager.PROTOCOL_DNS_SD, l)
    }

    fun stop() {
        registered?.let {
            try {
                nsd.unregisterService(it)
            } catch (e: IllegalArgumentException) {
                Log.i(TAG, "was not announced: $e")
            }
        }
        registered = null
        server?.let(::shut)
        server = null
        listening = null
        asking?.let(::shut)
        asking = null
        invite = null
    }

    /** The person's answer. The invite comes back when there still is one. */
    fun answer(yes: Boolean): Invite? {
        val i = invite ?: return null
        val c = asking ?: return null
        invite = null
        asking = null
        if (!yes) quiet[i.address.host] = System.currentTimeMillis() + 30_000
        scope.launch(Dispatchers.IO) { reply(c, if (yes) BeaconMessage.coming() else BeaconMessage.no()) }
        return i.takeIf { yes }
    }

    private fun serve(c: Socket) {
        val ip = BeaconMessage.nearby(c.inetAddress) ?: return shut(c)
        val m = try {
            // Someone who connects and says nothing doesn't stay.
            c.soTimeout = 5000
            BeaconMessage.parse(line(c))
        } catch (e: IOException) {
            Log.i(TAG, "a computer left: $e")
            null
        }
        when (m) {
            null -> shut(c)
            BeaconMessage.Who -> reply(c, BeaconMessage.screen(name))
            is BeaconMessage.Ask -> scope.launch(Dispatchers.Main) {
                if (listening == null || asking != null || (quiet[ip] ?: 0) > System.currentTimeMillis()) {
                    launch(Dispatchers.IO) { reply(c, BeaconMessage.no()) }
                } else {
                    asking = c
                    invite = Invite(m.host, Address(ip, m.port), m.token)
                    launch(Dispatchers.IO) { watch(c) }
                }
            }
        }
    }

    /** The computer stopped waiting: take the question away. */
    private fun watch(c: Socket) {
        try {
            c.soTimeout = 0
            c.getInputStream().read()
        } catch (_: IOException) {
            // Closed, here or there.
        }
        scope.launch(Dispatchers.Main) {
            if (asking === c) {
                asking = null
                invite = null
                shut(c)
            }
        }
    }

    private fun line(c: Socket): String {
        val all = StringBuilder()
        val from = c.getInputStream()
        while (all.length < 4096) {
            val b = from.read()
            if (b == -1 || b == '\n'.code) break
            all.append(b.toChar())
        }
        // Collected byte by byte: put the letters back together.
        return String(all.toString().toByteArray(Charsets.ISO_8859_1), Charsets.UTF_8)
    }

    private fun reply(c: Socket, m: JSONObject) {
        try {
            c.getOutputStream().apply {
                write("$m\n".toByteArray())
                flush()
            }
        } catch (e: IOException) {
            Log.i(TAG, "a computer left: $e")
        }
        shut(c)
    }

    private fun shut(c: java.io.Closeable) {
        try {
            c.close()
        } catch (e: IOException) {
            Log.i(TAG, "closing: $e")
        }
    }

    companion object {
        const val PORT = 47111
    }
}
