package app.deskspan.screen

import android.content.Context
import android.util.Log
import androidx.core.content.edit
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

data class Paired(val id: String, val key: String, val host: String, val address: Address, val service: String? = null)

/** The computers this device is paired with: in the app's private files, never backed up. */
class Store(context: Context) {
    private val prefs = context.getSharedPreferences("computers", Context.MODE_PRIVATE)

    fun load(): List<Paired> = try {
        val a = JSONArray(prefs.getString("list", "[]"))
        List(a.length()) {
            val o = a.getJSONObject(it)
            Paired(
                o.getString("id"), o.getString("key"), o.getString("host"),
                Address(o.getString("address"), o.getInt("port")),
                if (o.isNull("service")) null else o.getString("service"),
            )
        }
    } catch (e: JSONException) {
        Log.e(TAG, "the saved computers can't be read", e)
        emptyList()
    }

    fun save(list: List<Paired>) = prefs.edit {
        putString(
            "list",
            JSONArray(
                list.map {
                    JSONObject().put("id", it.id).put("key", it.key).put("host", it.host)
                        .put("address", it.address.host).put("port", it.address.port).putOpt("service", it.service)
                },
            ).toString(),
        )
    }
}

const val TAG = "DeskSpan"
