package app.yozma.keyboard

import kotlin.math.abs

/**
 * The space bar: a tap writes a space, a hold of `holdMs` with the finger still starts listening
 * until it is let go, and a slide to the side moves the cursor one letter per `stepPx`.
 */
class HoldToTalk(private val holdMs: Long = 300, private val slopPx: Float = 24f, private val stepPx: Float = 32f) {
    enum class Release { SPACE, FINISH, NONE }

    private var downAt = 0L
    private var down = false
    private var applied = 0

    /** Listening because of this hold. */
    var talking = false
        private set

    /** The finger slid: the cursor follows it, and no space or dictation comes of this touch. */
    var sliding = false
        private set

    fun down(now: Long) {
        downAt = now
        down = true
        talking = false
        sliding = false
        applied = 0
    }

    /** `dx` is the distance from where the finger came down. Returns letters to move the cursor by. */
    fun move(dx: Float): Int {
        if (!down || talking) return 0
        if (!sliding && abs(dx) > slopPx) sliding = true
        if (!sliding) return 0
        val target = (dx / stepPx).toInt()
        val delta = target - applied
        applied = target
        return delta
    }

    /** Whether, at `now`, the finger has been held long and still enough to start listening. */
    fun holdDue(now: Long): Boolean = down && !talking && !sliding && now - downAt >= holdMs

    /** Listening did start. When it could not (a password box, no microphone), the touch stays a space. */
    fun started() {
        if (down) talking = true
    }

    fun up(): Release {
        val release = when {
            talking -> Release.FINISH
            sliding -> Release.NONE
            down -> Release.SPACE
            else -> Release.NONE
        }
        down = false
        talking = false
        sliding = false
        return release
    }
}

/**
 * A long press's choices in a row, in pixels: `left` is where the row starts and `cell` how wide each
 * one is. As on Gboard the first choice stands over the finger, so letting go without moving gives it;
 * where the row would run off the right side it goes the other way, the first choice at its right end.
 */
data class ChoiceRow(val options: List<String>, val left: Float, val cell: Float, val first: Int) {
    /** The choice over `x`, or the nearest one. */
    fun at(x: Float): Int = ((x - left) / cell).toInt().coerceIn(0, options.size - 1)

    companion object {
        /** `center` is the middle of the key held, `width` the keyboard's. */
        fun over(center: Float, options: List<String>, cell: Float, width: Float): ChoiceRow {
            val span = cell * options.size
            val start = center - cell / 2
            return if (start + span <= width || options.size == 1) {
                ChoiceRow(options, start.coerceAtMost(width - span).coerceAtLeast(0f), cell, first = 0)
            } else {
                ChoiceRow(options.reversed(), (start + cell - span).coerceAtMost(width - span).coerceAtLeast(0f), cell, first = options.size - 1)
            }
        }
    }
}

/**
 * The words of a dictation in the field: shown as composing text while they are heard (live text,
 * on the plans that have it), then committed in their place once the final text is ready. The
 * space in front is decided once, from the letter before the cursor when the first words came,
 * because the field's own text then includes the preview.
 */
class Composer {
    sealed class Edit {
        /** `setComposingText` */
        data class Compose(val text: String) : Edit()

        /** `commitText`, which replaces any composing text. */
        data class Commit(val text: String) : Edit()

        /** The preview goes, nothing in its place. */
        data object Clear : Edit()
    }

    private var prefix: String? = null

    var composing = false
        private set

    fun live(text: String, before: () -> Char?): Edit? {
        if (text.isEmpty()) return clear()
        val space = prefix ?: spaceBefore(before(), text).also { prefix = it }
        composing = true
        return Edit.Compose(space + text)
    }

    fun commit(text: String, before: () -> Char?): Edit.Commit {
        // Without a preview, the field's text is the person's own, so it can be read now.
        val space = if (composing) prefix.orEmpty() else spaceBefore(before(), text)
        reset()
        return Edit.Commit(space + text)
    }

    fun clear(): Edit? {
        val had = composing
        reset()
        return if (had) Edit.Clear else null
    }

    private fun reset() {
        prefix = null
        composing = false
    }

    companion object {
        /** A space between the old text and the new, unless one is there or punctuation starts it. */
        fun spaceBefore(before: Char?, text: String): String = when {
            before == null || text.isEmpty() -> ""
            before.isWhitespace() -> ""
            text[0] in ".,!?;:)…" -> ""
            else -> " "
        }
    }
}

/**
 * Watches the field after a dictation lands, the way the desktop does: if the person fixes a word
 * of it and then sends the message (the field empties), leaves the field, or a minute passes, the
 * last reading that still holds a fix is what the dictionary learns from. `fixes` is the core's
 * `findWordFixes` count, passed in so this stays plain Kotlin.
 */
class CorrectionWatch(
    private val inserted: String,
    val before: String,
    private val looks: Int = 60,
    private val fixes: (inserted: String, before: String, after: String) -> Int,
) {
    sealed class Verdict {
        data object Watching : Verdict()

        /** Learn from `inserted`, `before` and `after`, through the core. */
        data class Learn(val inserted: String, val before: String, val after: String) : Verdict()

        /** Nothing was fixed. */
        data object Nothing : Verdict()
    }

    private var last = before
    private var seen = 0
    private val unchanged = even(before)
    var finished = false
        private set

    /** One reading of the field; null when it cannot be read any more (another field, a password box). */
    fun look(field: String?): Verdict {
        if (finished) return Verdict.Nothing
        seen++
        when {
            field == null || field.isBlank() -> return end()
            even(field) == unchanged -> {}
            // A reading half-way through a word holds no fix yet: it is passed over, not the end.
            fixes(inserted, before, field) > 0 -> last = field
        }
        return if (seen >= looks) end() else Verdict.Watching
    }

    /** Focus left the field, or the keyboard closed: what was seen so far is all there is. */
    fun end(): Verdict {
        if (finished) return Verdict.Nothing
        finished = true
        return if (last != before) Verdict.Learn(inserted, before, last) else Verdict.Nothing
    }

    private fun even(text: String) = text.trim().split(Regex("\\s+")).joinToString(" ")
}
