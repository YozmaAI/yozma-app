package app.yozma

import android.os.Handler
import android.os.Looper
import android.util.Log
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * What the spike learned, for the screen and for `adb logcat -s YozmaSpike`. Only facts about
 * the device and the attempt go here: never anything a person said or typed.
 */
object Diag {
    private const val TAG = "YozmaSpike"
    private const val KEEP = 60
    private val lines = ArrayDeque<String>()
    private val main = Handler(Looper.getMainLooper())
    private val clock = SimpleDateFormat("HH:mm:ss", Locale.ROOT)

    @Volatile
    var listener: (() -> Unit)? = null

    fun log(message: String) {
        Log.i(TAG, message)
        synchronized(lines) {
            lines.addLast("${clock.format(Date())}  $message")
            while (lines.size > KEEP) lines.removeFirst()
        }
        main.post { listener?.invoke() }
    }

    fun text(): String = synchronized(lines) { lines.joinToString("\n") }
}
