package app.yozma

/**
 * A voice message or audio file another app's share sheet hands to Yozma (in Telegram: a voice
 * message's Share, then Yozma). Read here without Android, so the choices can be tested.
 */
object SharedAudio {
    const val SEND = "android.intent.action.SEND"
    const val SEND_MULTIPLE = "android.intent.action.SEND_MULTIPLE"

    /** Telegram sends its voice messages as audio/ogg; some apps say application/ogg. */
    fun isAudio(type: String?): Boolean {
        val kind = type?.lowercase() ?: return false
        return kind.startsWith("audio/") || kind == "application/ogg" || kind == "application/x-ogg"
    }

    /** The one file to turn into text: the one shared, or the first of several. Files go one at a time. */
    fun <T> pick(action: String?, type: String?, single: T?, several: List<T>?): T? {
        if (!isAudio(type)) return null
        return when (action) {
            SEND -> single ?: several?.firstOrNull()
            SEND_MULTIPLE -> several?.firstOrNull() ?: single
            else -> null
        }
    }

    enum class Route {
        /** Straight to text on the Files tab. */
        TRANSCRIBE,

        /** The Files tab with its note about the plans: the plan has no files. */
        PLANS,

        /** Setup is not finished: the file waits for its end. */
        WAIT,
    }

    /** `filesOnPlan` is the account's word, null while it is not known: then the core asks the plan itself. */
    fun route(onboarded: Boolean, filesOnPlan: Boolean?): Route = when {
        !onboarded -> Route.WAIT
        filesOnPlan == false -> Route.PLANS
        else -> Route.TRANSCRIBE
    }
}
