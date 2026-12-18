package app.yozma

import android.content.Context
import android.os.Handler
import android.os.Looper
import app.yozma.core.Yozma
import java.util.concurrent.Executors

/**
 * The one Rust core in the process. Its calls that reach the network block, so they run on a
 * single background thread here and their results come back on the main thread.
 */
object Core {
    /** The live backend: the phone cannot reach a backend on the development PC. */
    private const val BASE_URL = "https://api.yozma.app"

    private val worker = Executors.newSingleThreadExecutor { Thread(it, "yozma-calls") }
    private val main = Handler(Looper.getMainLooper())

    @Volatile
    private var core: Yozma? = null

    fun get(context: Context): Yozma = core ?: synchronized(this) {
        core ?: run {
            val app = context.applicationContext
            Yozma(BASE_URL, BuildConfigVersion.name(app), app.filesDir.absolutePath, SecretVault(app)).also {
                core = it
                watchNetwork(app, it)
            }
        }
    }

    /** The core sends big donated voices only on a network that costs nothing per byte. */
    private fun watchNetwork(context: Context, core: Yozma) {
        val connectivity = context.getSystemService(android.net.ConnectivityManager::class.java) ?: return
        runCatching {
            connectivity.registerDefaultNetworkCallback(object : android.net.ConnectivityManager.NetworkCallback() {
                override fun onCapabilitiesChanged(network: android.net.Network, capabilities: android.net.NetworkCapabilities) {
                    core.setUnmetered(capabilities.hasCapability(android.net.NetworkCapabilities.NET_CAPABILITY_NOT_METERED))
                }

                override fun onLost(network: android.net.Network) {
                    core.setUnmetered(false)
                }
            })
        }.onFailure { Diag.log("Tarmoqni kuzatib bo'lmadi: ${it.javaClass.simpleName}") }
    }

    /** Runs `work` off the main thread and hands its result, or its failure, back to the main thread. */
    fun <T> run(context: Context, work: (Yozma) -> T, done: (Result<T>) -> Unit) {
        val app = context.applicationContext
        worker.execute {
            val result = runCatching { work(get(app)) }
            main.post { done(result) }
        }
    }
}

/** The app's version as the backend should see it. */
object BuildConfigVersion {
    fun name(context: Context): String = try {
        context.packageManager.getPackageInfo(context.packageName, 0).versionName ?: "?"
    } catch (_: Exception) {
        "?"
    }
}
