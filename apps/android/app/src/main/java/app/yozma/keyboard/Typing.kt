package app.yozma.keyboard

import java.util.Locale

/**
 * The words this person types, with how often, for the suggestions over the keys. Plain Kotlin:
 * the service loads and saves the text form, so the tests can drive it without a phone.
 */
class WordMemory(private val limit: Int = 3_000) {
    private val counts = HashMap<String, Int>()

    /** One word a line, a tab, its count. Anything else on a line is skipped. */
    fun load(saved: String) {
        counts.clear()
        for (line in saved.lineSequence()) {
            val tab = line.lastIndexOf('\t')
            if (tab <= 0) continue
            val count = line.substring(tab + 1).toIntOrNull() ?: continue
            counts[line.substring(0, tab)] = count
        }
    }

    fun saved(): String = counts.entries.joinToString("\n") { "${it.key}\t${it.value}" }

    val size: Int get() = counts.size

    /** A word just finished. Kept in lower case; too short or not a word, it is not kept. */
    fun learn(word: String) {
        val key = word.lowercase(Locale.ROOT)
        if (key.length < 2 || !isWord(key)) return
        counts[key] = (counts[key] ?: 0) + 1
        if (counts.size > limit) {
            // The rarest go first; the newest of them, with one use, is as rare as any.
            val rarest = counts.entries.sortedBy { it.value }.take(counts.size - limit).map { it.key }
            rarest.forEach(counts::remove)
        }
    }

    fun forget(word: String) {
        counts.remove(word.lowercase(Locale.ROOT))
    }

    /**
     * Up to `max` words that start with what is typed, the most used first, in the case it was typed
     * in: a capital first letter stays one. The typed word itself counts only once it was used.
     */
    fun suggest(prefix: String, max: Int = 3): List<String> {
        if (prefix.isEmpty()) return emptyList()
        val key = prefix.lowercase(Locale.ROOT)
        val found = counts.entries
            .filter { it.key.startsWith(key) && it.key != key }
            .sortedWith(compareByDescending<Map.Entry<String, Int>> { it.value }.thenBy { it.key.length })
            .take(max)
            .map { it.key }
        val capital = prefix.first().isUpperCase()
        return found.map { word -> if (capital) word.replaceFirstChar { it.titlecase(Locale.ROOT) } else word }
    }

    companion object {
        /** Letters and the tick inside a word: "taʼlim" is one word, "a.b" is not. */
        fun isWord(text: String): Boolean = text.isNotEmpty() && text.all { it.isLetter() || it == 'ʼ' || it == '\'' || it == '-' } && text.first().isLetter()
    }
}

object Words {
    /** The word the cursor stands at the end of, from the text before it, or "" after a space. */
    fun current(before: CharSequence): String {
        var start = before.length
        while (start > 0 && (before[start - 1].isLetter() || before[start - 1] == 'ʼ')) start--
        return before.substring(start)
    }

    /**
     * How many characters back `count` whole words reach, with the spaces after each: what a swipe
     * left from backspace takes away. Stops at the start of the text.
     */
    fun backOver(before: CharSequence, count: Int): Int {
        var end = before.length
        repeat(count) {
            while (end > 0 && before[end - 1].isWhitespace()) end--
            if (end > 0 && !before[end - 1].isLetterOrDigit()) {
                end--
            } else {
                while (end > 0 && !before[end - 1].isWhitespace() && (before[end - 1].isLetterOrDigit() || before[end - 1] == 'ʼ')) end--
            }
        }
        return before.length - end
    }

    /**
     * Two spaces quickly after a word end a sentence, as on Gboard: the text before the second space
     * ends in a letter or digit and one space.
     */
    fun doubleSpaceMakesStop(before: CharSequence, sinceLastSpaceMs: Long): Boolean {
        if (sinceLastSpaceMs > DOUBLE_SPACE_MS || before.length < 2) return false
        val last = before[before.length - 1]
        val word = before[before.length - 2]
        return last == ' ' && word.isLetterOrDigit()
    }

    const val DOUBLE_SPACE_MS = 700L
}
