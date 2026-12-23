package app.yozma.keyboard

import android.content.Context

/** What the person chose for the keyboard, shared by the keyboard itself and the app's settings. */
class KeyboardPrefs(context: Context) {
    private val store = context.getSharedPreferences("keyboard", Context.MODE_PRIVATE)

    /** The language in use, or null before the keyboard has first opened. */
    var choice: LanguageChoice?
        get() = store.getString("language", null)?.let { LanguageChoice(KeyboardLanguage.from(it), store.getString("subtype", null)) }
        set(value) = store.edit().putString("language", value?.language?.tag).putString("subtype", value?.subtype).apply()

    /** A short buzz under every key. The keyboard's own switch, as on Gboard, whatever the phone's touch feedback is. */
    var vibrate: Boolean
        get() = store.getBoolean("vibrate", true)
        set(value) = store.edit().putBoolean("vibrate", value).apply()

    /** How many times the space bar was held to speak: the first few times it says that it can be. */
    var spaceHolds: Int
        get() = store.getInt("space_holds", 0)
        set(value) = store.edit().putInt("space_holds", value).apply()
}
