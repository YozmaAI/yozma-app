package app.yozma

import android.content.Context
import app.yozma.core.InviteInfo
import app.yozma.core.Yozma

/**
 * Inviting friends, as on the desktop (apps/desktop/src/invite.ts): the invite screen opens by
 * itself on the first visit and then at most once a week, never once the Plus week is earned, and
 * the phrase "mening Yozma taklifim" becomes the person's own link wherever they say it.
 */
object Invites {
    /** Said out loud anywhere, this phrase becomes the person's own invite link. */
    const val TRIGGER = "mening Yozma taklifim"

    /** The screen opens by itself on the first visit, then at most once in this many days. */
    const val EVERY_DAYS = 7

    private const val PREFS = "invite"
    private const val SHOWN = "shown_at"
    private const val SNIPPET = "snippet_code"
    private const val DAY_MS = 24L * 60 * 60 * 1000

    /** Whether the invite screen should open by itself now. */
    fun due(enabled: Boolean, mode: String, trialGranted: Boolean, lastShownAt: Long?, now: Long): Boolean {
        if (!enabled) return false
        if (mode == "plus_trial" && trialGranted) return false
        return lastShownAt == null || now - lastShownAt >= EVERY_DAYS * DAY_MS
    }

    fun due(info: InviteInfo, lastShownAt: Long?, now: Long) = due(info.enabled, info.mode, info.trialGranted, lastShownAt, now)

    fun lastShown(context: Context): Long? = prefs(context).getLong(SHOWN, 0L).takeIf { it > 0L }

    fun rememberShown(context: Context, now: Long) = prefs(context).edit().putLong(SHOWN, now).apply()

    /** Whether a snippet already answers to the invite phrase, whatever the capitals or spacing. */
    fun isInviteTrigger(trigger: String): Boolean =
        trigger.trim().replace(Regex("\\s+"), " ").lowercase() == TRIGGER.lowercase()

    /**
     * Adds the invite phrase to the snippets once for this code. Someone who deletes it is not given
     * it back: it is added again only if the code itself changes. The snippets follow the account,
     * so one the desktop already added counts. Blocks; returns whether one was added.
     */
    fun ensureSnippet(context: Context, core: Yozma, info: InviteInfo): Boolean {
        if (!info.enabled || info.code.isEmpty() || info.link.isEmpty()) return false
        val prefs = prefs(context)
        if (prefs.getString(SNIPPET, null) == info.code) return false
        val snippets = core.snippets()
        prefs.edit().putString(SNIPPET, info.code).apply()
        if (snippets.any { isInviteTrigger(it.trigger) }) return false
        core.saveSnippet(null, TRIGGER, info.link)
        return true
    }

    private fun prefs(context: Context) = context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
}
