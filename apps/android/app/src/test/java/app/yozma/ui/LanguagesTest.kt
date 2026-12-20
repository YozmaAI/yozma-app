package app.yozma.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** The languages ticked in setup become the same dictation languages the desktop writes. */
class LanguagesTest {
    @Test
    fun uzbekListensFirstWheneverItIsTicked() {
        assertEquals(listOf("uz-UZ", "ru-RU", "en-US"), speechLanguagesFor(uzbek = true, russian = true))
        assertEquals(listOf("uz-UZ", "en-US"), speechLanguagesFor(uzbek = true, russian = false))
        assertEquals(listOf("ru-RU", "en-US"), speechLanguagesFor(uzbek = false, russian = true))
        assertNull(speechLanguagesFor(uzbek = false, russian = false))
    }

    @Test
    fun whatSetupSavesReadsBackAsTheSameChoiceInSettings() {
        assertEquals(0, speechChoiceOf(speechLanguagesFor(uzbek = true, russian = true)!!))
        assertEquals(1, speechChoiceOf(speechLanguagesFor(uzbek = true, russian = false)!!))
        assertEquals(SPEECH_RUSSIAN, speechChoiceOf(speechLanguagesFor(uzbek = false, russian = true)!!))
    }
}
