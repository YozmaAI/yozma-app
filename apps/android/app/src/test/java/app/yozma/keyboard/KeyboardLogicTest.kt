package app.yozma.keyboard

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class LayoutsTest {
    private fun chars(language: KeyboardLanguage, page: Page = Page.LETTERS) =
        Layouts.rows(language, page).flatMap { it.keys }.filter { it.kind == KeyKind.CHAR }

    private fun reachable(language: KeyboardLanguage) =
        chars(language).flatMap { listOf(it.text) + it.more }.toSet()

    @Test
    fun uzbekLatinIsGboardsLayoutWithTheNewLetters() {
        val rows = Layouts.rows(KeyboardLanguage.UZ_LATN, Page.LETTERS)
        assertFalse(rows.first().short)
        assertEquals("qşertyuiopö".map { it.toString() }, rows[0].keys.map { it.text })
        assertEquals("asdfghjklğʼ".map { it.toString() }, rows[1].keys.map { it.text })
        assertEquals(listOf("", "z", "x", "ç", "v", "b", "n", "m", ""), rows[2].keys.map { it.text })
        assertEquals(KeyKind.SHIFT, rows[2].keys.first().kind)
        assertEquals(KeyKind.BACKSPACE, rows[2].keys.last().kind)
        // The old letters stay a long press away, and the top row shows its digits.
        assertEquals("w", rows[0].keys[1].more.first())
        assertEquals("2", rows[0].keys[1].hint)
        assertEquals("c", rows[2].keys[3].more.first())
        // The letter rows are eleven keys wide; the third stretches shift and backspace to the edges.
        for (row in rows.take(2)) assertEquals(11f, row.keys.sumOf { it.width.toDouble() }.toFloat() + 2 * row.inset)
        assertEquals(0f, rows[2].inset)
        val more = chars(KeyboardLanguage.UZ_LATN).associate { it.text to it.more }
        assertEquals("ö", more.getValue("o").first())
        assertEquals("ğ", more.getValue("g").first())
        assertEquals("ş", more.getValue("s").first())
        // English has no extra row, but the letters are still a long press away.
        assertFalse(Layouts.rows(KeyboardLanguage.EN, Page.LETTERS).first().short)
        assertTrue(reachable(KeyboardLanguage.EN).containsAll(listOf("ö", "ğ", "ş", "ç")))
    }

    @Test
    fun everyLatinLetterIsThere() {
        val letters = reachable(KeyboardLanguage.UZ_LATN)
        for (ch in 'a'..'z') assertTrue("$ch", ch.toString() in letters)
    }

    @Test
    fun uzbekCyrillicHasItsFourLetters() {
        val letters = reachable(KeyboardLanguage.UZ_CYRL)
        for (letter in listOf("ў", "қ", "ғ", "ҳ", "ё", "ъ")) assertTrue(letter, letter in letters)
        for (ch in 'а'..'я') assertTrue("$ch", ch.toString() in letters)
        assertEquals("ў", chars(KeyboardLanguage.UZ_CYRL).first { it.text == "у" }.more.first())
        // Russian keeps the plain ЙЦУКЕН without Uzbek's row.
        assertFalse(Layouts.rows(KeyboardLanguage.RU, Page.LETTERS).first().short)
        assertTrue("ё" in reachable(KeyboardLanguage.RU))
    }

    @Test
    fun theTopRowGivesDigitsOnALongPress() {
        val top = Layouts.rows(KeyboardLanguage.EN, Page.LETTERS)[0].keys
        assertEquals("1", top.first().more.last())
        assertEquals("0", top.last().more.last())
    }

    @Test
    fun everyPageHasTheKeysToGetAround() {
        for (language in KeyboardLanguage.entries) {
            // The emoji panel draws its own way back.
            for (page in Page.entries.filter { it != Page.EMOJI && it != Page.CLIPBOARD }) {
                val kinds = Layouts.rows(language, page).flatMap { it.keys }.map { it.kind }.toSet()
                for (needed in listOf(KeyKind.BACKSPACE, KeyKind.ENTER, KeyKind.SPACE, KeyKind.GLOBE)) {
                    assertTrue("$language $page lacks $needed", needed in kinds)
                }
                if (page == Page.LETTERS) assertTrue(KeyKind.SHIFT in kinds && KeyKind.SYMBOLS in kinds)
                else assertTrue(KeyKind.LETTERS in kinds)
            }
        }
        val digits = chars(KeyboardLanguage.UZ_LATN, Page.SYMBOLS).map { it.text }
        assertTrue(digits.containsAll("0123456789".map { it.toString() }))
    }

    @Test
    fun shiftUppercasesLettersAndTheirLongPress() {
        val key = chars(KeyboardLanguage.UZ_LATN).first { it.text == "s" }
        assertEquals("S", key.label(upper = true))
        assertEquals("Ş", key.alternatives(upper = true).first())
        assertEquals("Ў", upperOf("ў"))
    }

    @Test
    fun subtypeTagsChooseTheLayout() {
        assertEquals(KeyboardLanguage.UZ_CYRL, KeyboardLanguage.from("uz-Cyrl"))
        assertEquals(KeyboardLanguage.UZ_LATN, KeyboardLanguage.from("uz_UZ"))
        assertEquals(KeyboardLanguage.RU, KeyboardLanguage.from("ru_RU"))
        assertEquals(KeyboardLanguage.EN, KeyboardLanguage.from("en-US"))
        assertEquals(KeyboardLanguage.UZ_LATN, KeyboardLanguage.from(null))
    }

    @Test
    fun theGlobeGoesRoundUzbekRussianAndEnglish() {
        val round = generateSequence(KeyboardLanguage.UZ_LATN) { it.next() }.take(4).toList()
        assertEquals(listOf(KeyboardLanguage.UZ_LATN, KeyboardLanguage.RU, KeyboardLanguage.EN, KeyboardLanguage.UZ_LATN), round)
        // Cyrillic, chosen in Android's list, is not a dead end.
        assertEquals(KeyboardLanguage.UZ_LATN, KeyboardLanguage.UZ_CYRL.next())
    }

    @Test
    fun theGlobesChoiceStaysUntilAndroidNamesAnotherLanguage() {
        val russian = LanguageChoice(KeyboardLanguage.UZ_LATN, "uz-Latn").next()
        assertEquals(KeyboardLanguage.RU, russian.language)
        // The keyboard opens again, or comes back from another one: Android still says Uzbek.
        assertEquals(russian, russian.named("uz-Latn"))
        assertEquals(russian, russian.named(null))
        // Chosen in Android's own list: that one counts.
        assertEquals(LanguageChoice(KeyboardLanguage.EN, "en-US"), russian.named("en-US"))
    }
}

class ChoiceRowTest {
    private val width = 1000f

    @Test
    fun theFirstChoiceStandsOverTheFinger() {
        val middle = ChoiceRow.over(center = 400f, options = listOf("é", "ë", "3"), cell = 100f, width = width)
        assertEquals("é", middle.options[middle.first])
        // A finger that trembles within the key still gives it; one cell along is the next.
        for (x in listOf(360f, 400f, 440f)) assertEquals(middle.first, middle.at(x))
        assertEquals("ë", middle.options[middle.at(500f)])
        assertEquals("3", middle.options[middle.at(5_000f)])
    }

    @Test
    fun atTheEdgesTheRowStaysOnScreenAndTheFirstChoiceUnderTheFinger() {
        val left = ChoiceRow.over(center = 40f, options = listOf("à", "ä"), cell = 100f, width = width)
        assertEquals(0f, left.left)
        assertEquals("à", left.options[left.at(40f)])

        val signs = listOf("!", "?", ",", ":", ";", "-", "…")
        val right = ChoiceRow.over(center = 850f, options = signs, cell = 100f, width = width)
        assertTrue(right.left >= 0f && right.left + right.cell * signs.size <= width)
        assertEquals("!", right.options[right.first])
        assertEquals("!", right.options[right.at(850f)])
        assertEquals("?", right.options[right.at(750f)])

        val last = ChoiceRow.over(center = 960f, options = listOf("'", "‘", "’"), cell = 100f, width = width)
        assertEquals("'", last.options[last.at(960f)])
    }
}

class ShiftTest {
    @Test
    fun oneTapIsOneCapitalTwoQuickTapsLock() {
        val shift = Shift(doubleTapMs = 300)
        shift.tap(1_000)
        assertTrue(shift.upper)
        shift.typed()
        assertFalse(shift.upper)

        shift.tap(2_000)
        assertEquals(Shift.State.LOCKED, shift.tap(2_200))
        shift.typed()
        assertTrue(shift.upper)
        assertEquals(Shift.State.OFF, shift.tap(3_000))

        // Two slow taps: on, then off.
        shift.tap(4_000)
        assertEquals(Shift.State.OFF, shift.tap(5_000))
    }

    @Test
    fun theFieldAsksForCapitalsUnlessTheyAreLocked() {
        val shift = Shift()
        shift.auto(capitalize = true)
        assertEquals(Shift.State.ONCE, shift.state)
        shift.auto(capitalize = false)
        assertEquals(Shift.State.OFF, shift.state)
        shift.tap(0)
        shift.tap(100)
        shift.auto(capitalize = false)
        assertEquals(Shift.State.LOCKED, shift.state)
    }
}

class EnterAndFieldTest {
    private val text = 1
    private val multiLine = 0x20000

    @Test
    fun enterFollowsTheField() {
        assertEquals(EnterAction.SEND, Enter.action(imeOptions = 4, inputType = text))
        assertEquals(EnterAction.SEARCH, Enter.action(imeOptions = 3, inputType = text))
        assertEquals(EnterAction.NEWLINE, Enter.action(imeOptions = 4 or 0x40000000, inputType = text))
        // A chat box that asks to send on enter shows send, as on Gboard, even with several lines.
        assertEquals(EnterAction.SEND, Enter.action(imeOptions = 4, inputType = text or multiLine))
        assertEquals(EnterAction.NEWLINE, Enter.action(imeOptions = 0, inputType = text))
        assertNull(Enter.code(EnterAction.NEWLINE))
        assertEquals(6, Enter.code(EnterAction.DONE))
    }

    @Test
    fun passwordBoxesAreNeverHeardOrRead() {
        assertTrue(FieldRules.secret(text or 0x80))
        assertTrue(FieldRules.secret(text or 0x90))
        assertTrue(FieldRules.secret(text or 0xe0))
        assertTrue(FieldRules.secret(2 or 0x10))
        assertFalse(FieldRules.secret(text))
        assertFalse(FieldRules.secret(text or 0x20)) // an email address
        assertFalse(FieldRules.mayLearn(text, 0x1000000))
        assertFalse(FieldRules.mayLearn(text or 0x80, 0))
        assertTrue(FieldRules.mayLearn(text, 0))
    }
}

class HoldToTalkTest {
    @Test
    fun aShortTapIsASpace() {
        val hold = HoldToTalk(holdMs = 300)
        hold.down(0)
        assertFalse(hold.holdDue(120))
        assertEquals(HoldToTalk.Release.SPACE, hold.up())
    }

    @Test
    fun aStillHoldListensUntilLetGo() {
        val hold = HoldToTalk(holdMs = 300)
        hold.down(0)
        assertFalse(hold.holdDue(299))
        assertTrue(hold.holdDue(300))
        hold.started()
        assertFalse("it starts once", hold.holdDue(900))
        // The finger may wander while talking: no cursor moves then.
        assertEquals(0, hold.move(200f))
        assertEquals(HoldToTalk.Release.FINISH, hold.up())
    }

    @Test
    fun aHoldThatCouldNotListenIsStillASpace() {
        val hold = HoldToTalk(holdMs = 300)
        hold.down(0)
        assertTrue(hold.holdDue(400))
        assertEquals(HoldToTalk.Release.SPACE, hold.up())
    }

    @Test
    fun slidingMovesTheCursorInsteadOfTalking() {
        val hold = HoldToTalk(holdMs = 300, slopPx = 20f, stepPx = 30f)
        hold.down(0)
        assertEquals(0, hold.move(10f))
        assertEquals(1, hold.move(35f))
        assertEquals(2, hold.move(95f))
        assertEquals(-4, hold.move(-35f))
        assertFalse(hold.holdDue(1_000))
        assertEquals(HoldToTalk.Release.NONE, hold.up())
    }
}

class ComposerTest {
    @Test
    fun liveWordsAreComposedThenCommittedInTheirPlace() {
        val composer = Composer()
        var asked = 0
        val before = { asked++; 'a' }
        assertEquals(Composer.Edit.Compose(" salom"), composer.live("salom", before))
        assertEquals(Composer.Edit.Compose(" salom dunyo"), composer.live("salom dunyo", before))
        // The space was decided once: later the field holds the preview itself.
        assertEquals(1, asked)
        assertEquals(Composer.Edit.Commit(" Salom, dunyo."), composer.commit("Salom, dunyo.", { 'o' }))
        assertFalse(composer.composing)
    }

    @Test
    fun withoutLiveTextTheFieldDecidesTheSpace() {
        val composer = Composer()
        assertEquals(Composer.Edit.Commit("Salom"), composer.commit("Salom", { null }))
        assertEquals(Composer.Edit.Commit("Salom"), composer.commit("Salom", { ' ' }))
        assertEquals(Composer.Edit.Commit(" Salom"), composer.commit("Salom", { 'x' }))
        assertEquals(Composer.Edit.Commit(", dedi"), composer.commit(", dedi", { 'x' }))
    }

    @Test
    fun aCancelledDictationLeavesNothing() {
        val composer = Composer()
        composer.live("salom", { null })
        assertEquals(Composer.Edit.Clear, composer.clear())
        assertNull("nothing to clear twice", composer.clear())
        // An empty preview clears it too, and the next one decides its space again.
        composer.live("bir", { 'x' })
        assertEquals(Composer.Edit.Clear, composer.live("", { 'x' }))
        assertEquals(Composer.Edit.Compose("ikki"), composer.live("ikki", { ' ' }))
    }
}

class CorrectionWatchTest {
    /** Stands in for the core: a fix is any change that still ends with the inserted text's last word. */
    private val fixes = { _: String, _: String, after: String -> if (after.endsWith("dunyo")) 1 else 0 }

    @Test
    fun aFixThenSendingLearnsFromTheLastFixedText() {
        val watch = CorrectionWatch("salom dunyo", "Men: salom dunyo", fixes = fixes)
        assertEquals(CorrectionWatch.Verdict.Watching, watch.look("Men: salom dunyo"))
        assertEquals(CorrectionWatch.Verdict.Watching, watch.look("Men: sal dunyo"))
        assertEquals(CorrectionWatch.Verdict.Watching, watch.look("Men: salam dunyo"))
        assertEquals(CorrectionWatch.Verdict.Learn("salom dunyo", "Men: salom dunyo", "Men: salam dunyo"), watch.look(""))
        assertTrue(watch.finished)
        assertEquals(CorrectionWatch.Verdict.Nothing, watch.look("more"))
    }

    @Test
    fun nothingFixedLearnsNothing() {
        val watch = CorrectionWatch("salom dunyo", "salom dunyo", looks = 3, fixes = fixes)
        watch.look("salom  dunyo ")
        watch.look("salom dunyo!")
        assertEquals(CorrectionWatch.Verdict.Nothing, watch.look("salom dunyo"))
    }

    @Test
    fun leavingTheFieldEndsTheWatchWithWhatWasSeen() {
        val watch = CorrectionWatch("salom dunyo", "salom dunyo", fixes = fixes)
        watch.look("salam dunyo")
        assertEquals(CorrectionWatch.Verdict.Learn("salom dunyo", "salom dunyo", "salam dunyo"), watch.look(null))
    }

    @Test
    fun aMinuteIsTheLongestWatch() {
        val watch = CorrectionWatch("salom dunyo", "salom dunyo", looks = 2, fixes = fixes)
        assertEquals(CorrectionWatch.Verdict.Watching, watch.look("salam dunyo"))
        assertEquals(CorrectionWatch.Verdict.Learn("salom dunyo", "salom dunyo", "salam dunyo"), watch.look("salam dunyo"))
    }
}

class TypingTest {
    @Test
    fun suggestionsAreTheMostUsedWordsThatStartWithWhatIsTyped() {
        val memory = WordMemory()
        repeat(4) { memory.learn("salom") }
        repeat(3) { memory.learn("sabr") }
        repeat(2) { memory.learn("Salomat") }
        assertEquals(listOf("salom", "sabr", "salomat"), memory.suggest("sa"))
        assertEquals(listOf("Salom", "Salomat"), memory.suggest("Sal"))
        // The typed word itself is no suggestion, and nothing is suggested before a letter.
        assertEquals(listOf("salomat"), memory.suggest("salom"))
        assertEquals(emptyList<String>(), memory.suggest(""))
    }

    @Test
    fun aSlipTypedOnceIsNoSuggestionAndOneTakenOffStaysOff() {
        val memory = WordMemory()
        memory.learn("salo")
        assertEquals(emptyList<String>(), memory.suggest("sa"))
        // The language's common words fill the room, after the person's own.
        val common = listOf("salom", "savol", "sayt", "sana")
        assertEquals(listOf("salom", "savol", "sayt"), memory.suggest("sa", common))
        repeat(2) { memory.learn("sabr") }
        assertEquals(listOf("sabr", "salom", "savol"), memory.suggest("sa", common))
        // Held to be rid of it: not from either list, not after it is typed again, not after a restart.
        memory.hide("salom")
        repeat(3) { memory.learn("salom") }
        val again = WordMemory().apply { load(memory.saved()) }
        assertEquals(listOf("sabr", "savol", "sayt"), again.suggest("sa", common))
    }

    @Test
    fun theCommonWordsCanBeTypedOnTheirOwnKeys() {
        for (language in KeyboardLanguage.GLOBE) {
            val keys = Layouts.rows(language, Page.LETTERS).flatMap { it.keys }.filter { it.kind == KeyKind.CHAR }
                .flatMap { listOf(it.text) + it.more }.toSet()
            val words = CommonWords.of(language)
            assertTrue("$language has too few words", words.size > 100)
            assertEquals("$language repeats a word", words.size, words.toSet().size)
            for (word in words) for (ch in word) assertTrue("$language: $ch in $word", ch.toString() in keys)
        }
    }

    @Test
    fun onlyWordsAreKeptAndTheyComeBackFromTheirSavedForm() {
        val memory = WordMemory(limit = 2)
        memory.learn("a")
        memory.learn("12345")
        memory.learn("taʼlim")
        memory.learn("taʼlim")
        memory.learn("kitob")
        memory.learn("qalam")
        assertEquals(2, memory.size)
        val again = WordMemory().apply { load(memory.saved()) }
        assertEquals(listOf("taʼlim"), again.suggest("ta"))
    }

    @Test
    fun theWordAtTheCursorAndWordsBackForBackspace() {
        assertEquals("yoz", Words.current("Salom, yoz"))
        assertEquals("", Words.current("Salom "))
        assertEquals("taʼ", Words.current("bu taʼ"))
        val text = "Bugun men maktabga "
        assertEquals("maktabga ".length, Words.backOver(text, 1))
        assertEquals("men maktabga ".length, Words.backOver(text, 2))
        assertEquals(text.length, Words.backOver(text, 9))
        assertEquals(1, Words.backOver("Salom,", 1))
    }

    @Test
    fun twoQuickSpacesAfterAWordEndTheSentence() {
        assertTrue(Words.doubleSpaceMakesStop("Salom ", 300))
        assertFalse(Words.doubleSpaceMakesStop("Salom ", 1_500))
        assertFalse(Words.doubleSpaceMakesStop("Salom. ", 300))
        assertFalse(Words.doubleSpaceMakesStop(" ", 300))
    }
}
