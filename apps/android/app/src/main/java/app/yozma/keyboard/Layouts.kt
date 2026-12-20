package app.yozma.keyboard

import java.util.Locale

/**
 * The keys of Yozma's keyboard, as plain data: what each key is, how wide, and what a long press
 * offers. No Android here, so the tests can read every layout.
 */
enum class KeyKind { CHAR, SHIFT, BACKSPACE, ENTER, SPACE, SYMBOLS, MORE_SYMBOLS, LETTERS, GLOBE }

/** `width` is in key widths; `more` is what a long press offers, the first one picked by default. */
data class Key(val kind: KeyKind, val text: String = "", val width: Float = 1f, val more: List<String> = emptyList()) {
    /** What the key writes, or shows, with shift on or off. */
    fun label(upper: Boolean): String = if (upper && kind == KeyKind.CHAR) upperOf(text) else text

    fun alternatives(upper: Boolean): List<String> = if (upper) more.map(::upperOf) else more
}

/** `inset` is empty room at each end, in key widths, as on the middle row of QWERTY. */
data class KeyRow(val keys: List<Key>, val inset: Float = 0f, val short: Boolean = false)

/** The four keyboards Android lists under Yozma, by the tag of their subtype. */
enum class KeyboardLanguage(val tag: String, val spaceLabel: String, val lettersLabel: String) {
    UZ_LATN("uz-Latn", "Özbekça", "ABC"),
    UZ_CYRL("uz-Cyrl", "Ўзбекча", "АБВ"),
    RU("ru", "Русский", "АБВ"),
    EN("en-US", "English", "ABC");

    companion object {
        /** From a subtype's language tag or old-style locale (`uz_UZ`, `ru_RU`, `en_US`). */
        fun from(tag: String?): KeyboardLanguage {
            val value = tag.orEmpty().replace('_', '-').lowercase(Locale.ROOT)
            return when {
                value.startsWith("uz") && "cyrl" in value -> UZ_CYRL
                value.startsWith("uz") -> UZ_LATN
                value.startsWith("ru") -> RU
                value.startsWith("en") -> EN
                else -> UZ_LATN
            }
        }
    }
}

enum class Page { LETTERS, SYMBOLS, MORE_SYMBOLS }

fun upperOf(text: String): String = text.uppercase(Locale.ROOT)

object Layouts {
    private val DIGITS = "1234567890".map { it.toString() }

    /** The 2026 alphabet's own letters, a long press away from the plain one. */
    private val LATIN_MORE = mapOf(
        "o" to listOf("ö"),
        "g" to listOf("ğ"),
        "s" to listOf("ş"),
        "c" to listOf("ç"),
        "e" to listOf("é", "ë"),
        "a" to listOf("à", "ä"),
        "u" to listOf("ü"),
    )

    private val CYRILLIC_MORE = mapOf(
        "у" to listOf("ў"),
        "к" to listOf("қ"),
        "г" to listOf("ғ"),
        "х" to listOf("ҳ"),
        "е" to listOf("ё"),
        "ь" to listOf("ъ"),
    )

    fun rows(language: KeyboardLanguage, page: Page): List<KeyRow> = when (page) {
        Page.LETTERS -> letters(language)
        Page.SYMBOLS -> symbols(language)
        Page.MORE_SYMBOLS -> moreSymbols(language)
    }

    private fun letters(language: KeyboardLanguage): List<KeyRow> {
        val latin = language == KeyboardLanguage.UZ_LATN || language == KeyboardLanguage.EN
        val rows = mutableListOf<KeyRow>()
        // Uzbek types ş and ç all the time: its letters get a row of their own, not only a long press.
        when (language) {
            KeyboardLanguage.UZ_LATN -> rows += KeyRow(listOf("ö", "ğ", "ş", "ç", "ʼ").map(::char), short = true)
            KeyboardLanguage.UZ_CYRL -> rows += KeyRow(listOf("ў", "қ", "ғ", "ҳ", "ё").map(::char), short = true)
            else -> {}
        }
        if (latin) {
            rows += KeyRow(withDigits("qwertyuiop", LATIN_MORE))
            rows += KeyRow("asdfghjkl".map { letter(it.toString(), LATIN_MORE) }, inset = 0.5f)
            rows += KeyRow(listOf(Key(KeyKind.SHIFT, width = 1.5f)) + "zxcvbnm".map { letter(it.toString(), LATIN_MORE) } + Key(KeyKind.BACKSPACE, width = 1.5f))
        } else {
            rows += KeyRow(withDigits("йцукенгшщзх", CYRILLIC_MORE))
            rows += KeyRow("фывапролджэ".map { letter(it.toString(), CYRILLIC_MORE) })
            rows += KeyRow(listOf(Key(KeyKind.SHIFT, width = 1.2f)) + "ячсмитьбю".map { letter(it.toString(), CYRILLIC_MORE) } + Key(KeyKind.BACKSPACE, width = 1.2f))
        }
        rows += bottom(language, Key(KeyKind.SYMBOLS, "?123", width = 1.5f))
        return rows
    }

    private fun symbols(language: KeyboardLanguage): List<KeyRow> = listOf(
        KeyRow(DIGITS.map(::char)),
        KeyRow(
            listOf(
                char("@"), char("#"), char("$", listOf("€", "₽", "£")), char("_"), char("&"),
                char("-", listOf("–", "—")), char("+", listOf("±")), char("("), char(")"), char("/"),
            ),
        ),
        KeyRow(
            listOf(Key(KeyKind.MORE_SYMBOLS, "=\\<", width = 1.5f)) +
                listOf(
                    char("*"), char("\"", listOf("«", "»", "“", "”")), char("'", listOf("ʼ", "‘", "’")), char(":"), char(";"),
                    char("!", listOf("¡")), char("?", listOf("¿")),
                ) +
                Key(KeyKind.BACKSPACE, width = 1.5f),
        ),
        bottom(language, Key(KeyKind.LETTERS, language.lettersLabel, width = 1.5f)),
    )

    private fun moreSymbols(language: KeyboardLanguage): List<KeyRow> = listOf(
        KeyRow(listOf("~", "`", "|", "•", "√", "π", "÷", "×", "¶", "∆").map(::char)),
        KeyRow(listOf("£", "€", "¥", "₽", "^", "°", "=", "{", "}", "\\").map(::char)),
        KeyRow(
            listOf(Key(KeyKind.SYMBOLS, "?123", width = 1.5f)) +
                listOf("%", "©", "®", "™", "[", "]", "<", ">").map(::char) +
                Key(KeyKind.BACKSPACE, width = 1.5f),
        ),
        bottom(language, Key(KeyKind.LETTERS, language.lettersLabel, width = 1.5f)),
    )

    /** The same on every page: the page key, the globe, comma, the long space, period, enter. */
    private fun bottom(language: KeyboardLanguage, pageKey: Key) = KeyRow(
        listOf(
            pageKey,
            Key(KeyKind.GLOBE),
            char(","),
            Key(KeyKind.SPACE, language.spaceLabel, width = 4.5f),
            char(".", listOf("!", "?", ",", ":", ";", "-", "…")),
            Key(KeyKind.ENTER, width = 1.5f),
        ),
    )

    private fun char(text: String, more: List<String> = emptyList()) = Key(KeyKind.CHAR, text, more = more)

    private fun letter(text: String, table: Map<String, List<String>>) = char(text, table[text].orEmpty())

    /** The top row: a long press gives the digit above it as well, as on most keyboards. */
    private fun withDigits(letters: String, table: Map<String, List<String>>): List<Key> =
        letters.mapIndexed { index, ch ->
            val text = ch.toString()
            val digit = DIGITS.getOrNull(index)
            char(text, table[text].orEmpty() + listOfNotNull(digit))
        }
}

/** Shift: one tap for the next letter, two quick taps for capitals until tapped again. */
class Shift(private val doubleTapMs: Long = 350) {
    enum class State { OFF, ONCE, LOCKED }

    var state = State.OFF
        private set
    private var lastTap = Long.MIN_VALUE / 2

    val upper: Boolean get() = state != State.OFF

    fun tap(now: Long): State {
        state = when (state) {
            State.OFF -> State.ONCE
            State.ONCE -> if (now - lastTap <= doubleTapMs) State.LOCKED else State.OFF
            State.LOCKED -> State.OFF
        }
        lastTap = now
        return state
    }

    /** After a letter: a single shift is used up. */
    fun typed() {
        if (state == State.ONCE) state = State.OFF
    }

    /** What the field asks for at the cursor (the start of a sentence), unless capitals are locked. */
    fun auto(capitalize: Boolean) {
        if (state != State.LOCKED) state = if (capitalize) State.ONCE else State.OFF
    }
}

/** What the enter key does in the field, from its EditorInfo. */
enum class EnterAction { NEWLINE, GO, SEARCH, SEND, NEXT, DONE, PREVIOUS }

object Enter {
    // EditorInfo's values, copied so this stays plain Kotlin for the tests.
    private const val ACTION_MASK = 0xff
    private const val GO = 2
    private const val SEARCH = 3
    private const val SEND = 4
    private const val NEXT = 5
    private const val DONE = 6
    private const val PREVIOUS = 7
    private const val NO_ENTER_ACTION = 0x40000000
    private const val CLASS_MASK = 0xf
    private const val CLASS_TEXT = 1
    private const val MULTI_LINE = 0x20000

    /** A multi-line field writes a new line, whatever action it also names. */
    fun action(imeOptions: Int, inputType: Int): EnterAction {
        val multiLine = inputType and CLASS_MASK == CLASS_TEXT && inputType and MULTI_LINE != 0
        if (imeOptions and NO_ENTER_ACTION != 0 || multiLine) return EnterAction.NEWLINE
        return when (imeOptions and ACTION_MASK) {
            GO -> EnterAction.GO
            SEARCH -> EnterAction.SEARCH
            SEND -> EnterAction.SEND
            NEXT -> EnterAction.NEXT
            DONE -> EnterAction.DONE
            PREVIOUS -> EnterAction.PREVIOUS
            else -> EnterAction.NEWLINE
        }
    }

    /** The EditorInfo action to perform, or null for a new line. */
    fun code(action: EnterAction): Int? = when (action) {
        EnterAction.NEWLINE -> null
        EnterAction.GO -> GO
        EnterAction.SEARCH -> SEARCH
        EnterAction.SEND -> SEND
        EnterAction.NEXT -> NEXT
        EnterAction.DONE -> DONE
        EnterAction.PREVIOUS -> PREVIOUS
    }
}

/** Never listen in, or learn from, a password box. Plain Kotlin over EditorInfo's numbers. */
object FieldRules {
    private const val CLASS_MASK = 0xf
    private const val VARIATION_MASK = 0xff0
    private const val CLASS_TEXT = 1
    private const val CLASS_NUMBER = 2
    private const val TEXT_PASSWORD = 0x80
    private const val TEXT_VISIBLE_PASSWORD = 0x90
    private const val TEXT_WEB_PASSWORD = 0xe0
    private const val NUMBER_PASSWORD = 0x10
    private const val NO_PERSONALIZED_LEARNING = 0x1000000

    fun secret(inputType: Int): Boolean {
        val variation = inputType and VARIATION_MASK
        return when (inputType and CLASS_MASK) {
            CLASS_TEXT -> variation == TEXT_PASSWORD || variation == TEXT_VISIBLE_PASSWORD || variation == TEXT_WEB_PASSWORD
            CLASS_NUMBER -> variation == NUMBER_PASSWORD
            else -> false
        }
    }

    /** Learning from fixes reads the field again; an incognito field or a password box says no. */
    fun mayLearn(inputType: Int, imeOptions: Int): Boolean = !secret(inputType) && imeOptions and NO_PERSONALIZED_LEARNING == 0
}
