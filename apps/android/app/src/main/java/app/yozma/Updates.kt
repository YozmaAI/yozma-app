package app.yozma

import android.content.Context
import android.os.Build
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL

/**
 * A copy installed from the site gets no updates from a store, so it asks the site itself, at most
 * twice a day. The APK is downloaded by the browser and installed by Android, which accepts it only
 * if it carries the same signature as the copy already installed: a file from anywhere else
 * cannot replace Yozma.
 */
object Updates {
    data class Available(val version: String, val code: Long, val url: String)

    private const val MANIFEST = "https://yozma.app/updates/android.json"
    private const val EVERY_MS = 12 * 60 * 60 * 1000L
    private const val PREFS = "updates"

    fun installedCode(context: Context): Long {
        val info = context.packageManager.getPackageInfo(context.packageName, 0)
        return if (Build.VERSION.SDK_INT >= 28) info.longVersionCode else @Suppress("DEPRECATION") info.versionCode.toLong()
    }

    /** Blocks; call it off the main thread. Null when there is nothing newer or no answer. */
    fun check(context: Context, force: Boolean = false): Available? {
        // Test builds come from this PC, not from the site.
        if (BuildConfigVersion.name(context).endsWith("-sinov")) return null
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val now = System.currentTimeMillis()
        if (!force && now - prefs.getLong("checked", 0) < EVERY_MS) return remembered(context)
        val connection = (URL(MANIFEST).openConnection() as HttpURLConnection).apply {
            connectTimeout = 8_000
            readTimeout = 8_000
            setRequestProperty("Accept", "application/json")
        }
        return try {
            if (connection.responseCode != 200) return null
            val json = JSONObject(connection.inputStream.bufferedReader().use { it.readText() })
            val found = Available(json.getString("version"), json.getLong("versionCode"), json.getString("url"))
            if (!acceptable(found.url)) return null
            prefs.edit().putLong("checked", now).putString("version", found.version).putLong("code", found.code).putString("url", found.url).apply()
            found.takeIf { it.code > installedCode(context) }
        } catch (e: Exception) {
            Diag.log("Yangilanishni tekshirib bo'lmadi: ${e.javaClass.simpleName}")
            null
        } finally {
            connection.disconnect()
        }
    }

    /** Only the site's own address over https: the manifest may not send anyone elsewhere. */
    fun acceptable(url: String): Boolean {
        val parsed = runCatching { java.net.URI(url) }.getOrNull() ?: return false
        return parsed.scheme == "https" && parsed.host == "yozma.app" && parsed.userInfo == null && parsed.port == -1 &&
            parsed.path.orEmpty().endsWith(".apk")
    }

    private fun remembered(context: Context): Available? {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val url = prefs.getString("url", null) ?: return null
        val found = Available(prefs.getString("version", "") ?: "", prefs.getLong("code", 0), url)
        return found.takeIf { it.code > installedCode(context) }
    }
}
