package app.yozma

import android.accessibilityservice.AccessibilityService
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.os.Build
import android.os.Bundle
import android.os.PersistableBundle
import android.text.InputType
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import app.yozma.core.FieldProblem
import app.yozma.core.FieldTarget
import app.yozma.core.InsertResult

/**
 * Knows whether a text field is focused, and writes into it. It reads only the focused field,
 * and never logs what is in it. Called on the main thread.
 */
class YozmaAccessibilityService : AccessibilityService() {

    /** What the last insertion changed, so that undo can put it back while nothing else has. */
    private data class Insertion(val target: FieldTarget, val before: String, val after: String, val caret: Int)

    private var last: Insertion? = null

    override fun onServiceConnected() {
        instance = this
        Diag.log("Accessibility ulandi")
        try {
            refreshField()
        } catch (e: RuntimeException) {
            Diag.log("Accessibility ulanishda: ${e.javaClass.simpleName}")
        }
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {
        // A strange window on some phone must never take the whole service down with it: Android
        // then marks it "not working" until it is switched off and on again.
        try {
            refreshField()
        } catch (e: RuntimeException) {
            Diag.log("Accessibility hodisasi: ${e.javaClass.simpleName}")
        }
    }

    override fun onInterrupt() {}

    override fun onDestroy() {
        if (instance === this) instance = null
        fieldListener?.invoke(false)
        super.onDestroy()
    }

    private fun focusedField(): AccessibilityNodeInfo? {
        // Searches every window, not only the active one: touching the button makes the overlay
        // the active window for a moment, and the field is in the app underneath.
        val node = findFocus(AccessibilityNodeInfo.FOCUS_INPUT) ?: return null
        return if (node.isEditable) node else null
    }

    private fun refreshField() {
        val node = focusedField()
        val usable = node != null && !isSecret(node)
        if (usable != lastUsable) {
            lastUsable = usable
            fieldListener?.invoke(usable)
        }
    }

    private fun targetOf(node: AccessibilityNodeInfo) = FieldTarget(node.packageName?.toString() ?: "?", node.windowId.toLong())

    fun captureTarget(): FieldTarget? {
        val node = focusedField() ?: return null
        if (isSecret(node)) return null
        return targetOf(node)
    }

    private fun currentText(node: AccessibilityNodeInfo): String {
        val raw = node.text?.toString().orEmpty()
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return raw
        if (node.isShowingHintText) return ""
        // Telegram draws its own hint and reports it as the text of an empty field without saying so:
        // "Message" would end up in front of the dictation. Text equal to the hint means empty.
        val hint = node.hintText?.toString()
        return if (!hint.isNullOrEmpty() && raw == hint) "" else raw
    }

    private fun setText(node: AccessibilityNodeInfo, text: String, caret: Int): Boolean {
        val setArgs = Bundle().apply {
            putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text)
        }
        if (!node.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, setArgs)) return false
        val selArgs = Bundle().apply {
            putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, caret)
            putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, caret)
        }
        node.performAction(AccessibilityNodeInfo.ACTION_SET_SELECTION, selArgs)
        node.refresh()
        // Some apps say yes and change nothing: only the field itself is proof. Trailing spaces an
        // app trims or adds do not count as a change.
        return currentText(node).trimEnd() == text.trimEnd()
    }

    /** Puts `text` at the cursor of the field `target` names, or of the focused field when it is null. */
    fun insert(target: FieldTarget?, text: String): InsertResult {
        val node = focusedField() ?: return InsertResult.Refused(FieldProblem.NOT_EDITABLE)
        val here = targetOf(node)
        if (target != null && here != target) {
            Diag.log("Kiritilmadi: fokus boshqa joyda (${here.packageName})")
            return InsertResult.Refused(FieldProblem.FOCUS_CHANGED)
        }
        if (isSecret(node)) return InsertResult.Refused(FieldProblem.PASSWORD)

        val old = currentText(node)
        var start = node.textSelectionStart
        var end = node.textSelectionEnd
        // Shape only, never the words: enough to see why an app reports its field oddly.
        Diag.log("Maydon: ${node.className?.toString()?.substringAfterLast('.')} uzunlik ${old.length}, belgi $start-$end, " +
            "hint ${if (node.hintText.isNullOrEmpty()) "yo'q" else "bor"}")
        // Without a cursor the reported text is not the field's own: Telegram reports its "Message"
        // placeholder that way. Splicing into it would keep the placeholder, so paste at the real cursor.
        val trusted = start >= 0 && end >= 0 && start <= old.length && end <= old.length
        if (start > end) start = end.also { end = start }
        val piece = if (trusted) withSpace(old, start, text) else text
        if (trusted) {
            val updated = old.substring(0, start) + piece + old.substring(end)
            val caret = start + piece.length
            if (setText(node, updated, caret)) {
                last = Insertion(here, old, updated, caret)
                Diag.log("Kiritildi: SET_TEXT (${here.packageName})")
                return InsertResult.Inserted(false)
            }
        } else if (old.isEmpty()) {
            // Telegram reports an empty field with no cursor. Empty, there is nothing to splice into:
            // the text simply becomes the field, without passing through the clipboard.
            if (setText(node, text, text.length)) {
                last = Insertion(here, old, text, text.length)
                Diag.log("Kiritildi: SET_TEXT bo'sh maydonga (${here.packageName})")
                return InsertResult.Inserted(false)
            }
        }

        // The last resort. A paste goes through the clipboard, where keyboards offer it again and
        // Android announces it, so the text is marked sensitive and the clipboard is put back after.
        val clipboard = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        val previous = runCatching { clipboard.primaryClip }.getOrNull()
        clipboard.setPrimaryClip(sensitiveClip(piece))
        if (node.performAction(AccessibilityNodeInfo.ACTION_PASTE)) {
            node.refresh()
            val after = currentText(node)
            val caret = if (trusted) start + piece.length else after.length
            last = Insertion(here, if (trusted) old else after.removeSuffix(piece), after, caret)
            Diag.log("Kiritildi: PASTE (${here.packageName})")
            restoreClipboard(clipboard, previous)
            return InsertResult.Inserted(true)
        }
        restoreClipboard(clipboard, previous)
        Diag.log("Kiritilmadi: SET_TEXT va PASTE ishlamadi (${here.packageName})")
        return InsertResult.Failed
    }

    /** A clip keyboards and the system treat as private: not offered as a suggestion, not previewed. */
    private fun sensitiveClip(text: String): ClipData = ClipData.newPlainText("Yozma", text).apply {
        description.extras = PersistableBundle().apply {
            putBoolean(if (Build.VERSION.SDK_INT >= 33) ClipDescription.EXTRA_IS_SENSITIVE else "android.content.extra.IS_SENSITIVE", true)
        }
    }

    /**
     * A moment after the paste, the clipboard holds again what the person had there. Android rarely
     * lets a service read it; when it could not be read, the dictation is cleared out of it instead.
     */
    private fun restoreClipboard(clipboard: ClipboardManager, previous: ClipData?) {
        android.os.Handler(mainLooper).postDelayed({
            runCatching {
                if (previous != null) {
                    clipboard.setPrimaryClip(previous)
                } else if (Build.VERSION.SDK_INT >= 28) {
                    clipboard.clearPrimaryClip()
                }
            }
        }, CLIPBOARD_RESTORE_MS)
    }

    /** What the field holds now, to learn from a fix. Null once focus has left it, or for a secret. */
    fun readField(target: FieldTarget): String? {
        val node = focusedField() ?: return null
        if (isSecret(node) || targetOf(node) != target) return null
        return currentText(node)
    }

    /** Takes back the last insertion, but only if the field still holds exactly what it left. */
    fun undo(target: FieldTarget): Boolean {
        val insertion = last ?: return false
        if (insertion.target != target) return false
        val node = focusedField() ?: return false
        val now = currentText(node)
        if (targetOf(node) != target || now != insertion.after) {
            Diag.log("Qaytarilmadi: maydon o'zgargan (${insertion.after.length} -> ${now.length})")
            return false
        }
        val caret = (insertion.caret - (insertion.after.length - insertion.before.length)).coerceIn(0, insertion.before.length)
        val done = setText(node, insertion.before, caret)
        if (done) last = null
        Diag.log("Qaytarish: ${if (done) "ha" else "yo'q"}")
        return done
    }

    fun copy(text: String): Boolean = try {
        val clipboard = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        clipboard.setPrimaryClip(ClipData.newPlainText("Yozma", text))
        true
    } catch (_: Exception) {
        false
    }

    companion object {
        @Volatile
        var instance: YozmaAccessibilityService? = null
            private set

        /** Called on the main thread whenever a usable text field gains or loses focus. */
        @Volatile
        var fieldListener: ((Boolean) -> Unit)? = null

        @Volatile
        private var lastUsable = false

        fun fieldActive(): Boolean = lastUsable

        /** Long enough for the app to have read the paste, short enough that nothing else did. */
        private const val CLIPBOARD_RESTORE_MS = 600L

        fun isSecret(node: AccessibilityNodeInfo): Boolean {
            if (node.isPassword) return true
            val type = node.inputType
            val klass = type and InputType.TYPE_MASK_CLASS
            val variation = type and InputType.TYPE_MASK_VARIATION
            if (klass == InputType.TYPE_CLASS_TEXT) {
                return variation == InputType.TYPE_TEXT_VARIATION_PASSWORD ||
                    variation == InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD ||
                    variation == InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD
            }
            if (klass == InputType.TYPE_CLASS_NUMBER) {
                return variation == InputType.TYPE_NUMBER_VARIATION_PASSWORD
            }
            return false
        }

        /** A space between the old text and the new, unless one is there or punctuation starts it. */
        fun withSpace(old: String, at: Int, text: String): String {
            if (at == 0 || text.isEmpty()) return text
            val before = old[at - 1]
            if (before.isWhitespace()) return text
            if (text[0] in ".,!?;:)") return text
            return " $text"
        }
    }
}
