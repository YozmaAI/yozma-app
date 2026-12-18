package app.yozma

import android.content.Context
import android.content.SharedPreferences

/** The spike's few settings. Mode A holds the microphone type all along, mode B only while listening. */
class Prefs(context: Context) {
    private val store: SharedPreferences = context.getSharedPreferences("spike", Context.MODE_PRIVATE)

    var modeB: Boolean
        get() = store.getBoolean("mode_b", false)
        set(value) = store.edit().putBoolean("mode_b", value).apply()

    var alwaysShow: Boolean
        get() = store.getBoolean("always", false)
        set(value) = store.edit().putBoolean("always", value).apply()

    var onRight: Boolean
        get() = store.getBoolean("right", true)
        set(value) = store.edit().putBoolean("right", value).apply()

    /** The person turned the button on and has not turned it off: bring it back after an update or reboot. */
    var wanted: Boolean
        get() = store.getBoolean("wanted", false)
        set(value) = store.edit().putBoolean("wanted", value).apply()

    /** -1 until the person moves the button. */
    var y: Int
        get() = store.getInt("y", -1)
        set(value) = store.edit().putInt("y", value).apply()
}
