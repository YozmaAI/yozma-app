package app.yozma.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The same promises the site's own tests make about its words, for the app's. */
class StringsTest {
    private val rows = allRows()
    private val placeholder = Regex("\\{\\d}")

    @Test
    fun everyLanguageHasEveryText() {
        assertTrue("too few texts to be the real table", rows.size > 150)
        for ((key, row) in rows) {
            assertTrue("$key has ${row.size} texts", row.size == 3 || row.size == 4)
            for (text in row) assertTrue("$key has a blank text", text.isNotBlank())
        }
    }

    @Test
    fun everyLanguageFillsTheSameSlots() {
        for ((key, row) in rows) {
            val slots = row.map { text -> placeholder.findAll(text).map { it.value }.toSet() }
            assertEquals("$key: {0}, {1} must appear in every language", 1, slots.toSet().size)
        }
    }

    @Test
    fun uzbekIsInTheNewAlphabet() {
        // 2026: ö ğ ş ç and the one sign ʼ. A plain apostrophe between letters is a typing shortcut,
        // except where a name meets its suffix ("Android'ning") or inside [[...]], where "o' g'" is
        // shown as an example on purpose; the product names keep their own spelling.
        val names = Regex("(Yozma|Google|Telegram|WhatsApp|Chrome|Android|Accessibility|Xiaomi|Samsung|Payme)['ʼ’]?")
        for ((key, row) in rows) {
            val uzbek = row[0].replace(Regex("\\[\\[.*?]]"), "").replace(names, "")
            assertFalse("$key: ${row[0]}", Regex("\\p{L}['ʻ’‘]\\p{L}|[ogOG]['ʻ’‘]").containsMatchIn(uzbek))
            assertFalse("$key still has sh or ch: ${row[0]}", Regex("(?i)sh|ch").containsMatchIn(uzbek))
        }
        val all = rows.values.joinToString(" ") { it[0] }
        for (letter in listOf("ö", "ğ", "ş", "ç")) assertTrue("no $letter anywhere", all.contains(letter))
    }

    @Test
    fun handWrittenCyrillicIsCyrillic() {
        for ((key, row) in rows) {
            if (row.size < 4) continue
            val withoutNames = row[3].replace(Regex("Yozma|Payme|Telegram|Google|Android"), "")
            assertFalse("$key: ${row[3]}", Regex("[A-Za-z]").containsMatchIn(withoutNames))
        }
    }

    @Test
    fun theDictationLanguageMatchesTheDesktop() {
        assertEquals(listOf("uz-UZ", "en-US"), speechLanguages(false))
        assertEquals(listOf("ru-RU", "en-US"), speechLanguages(true))
    }
}
