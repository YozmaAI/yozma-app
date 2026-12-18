package app.yozma.ui

import org.junit.Assert.assertEquals
import org.junit.Test

/** The style sample shows what the engine does to a text, and nothing more. */
class StyleTest {
    private val said = "Salom, ertaga tushlikka chiqamizmi? Soat 12 da boʻlsa, menga qulay."

    @Test
    fun aChoiceLeftFromOfficialUzbekReadsAsFormal() {
        assertEquals("formal", styleRule("official"))
        assertEquals("formal", styleRule(""))
        assertEquals("casual", styleRule("casual"))
        assertEquals("very_casual", styleRule("very_casual"))
    }

    @Test
    fun onlyTheLastStopAndSentenceCapitalsChangeNeverAWord() {
        assertEquals(said, styled(said, "formal"))
        assertEquals("Salom, ertaga tushlikka chiqamizmi? Soat 12 da boʻlsa, menga qulay", styled(said, "casual"))
        assertEquals("salom, ertaga tushlikka chiqamizmi? soat 12 da boʻlsa, menga qulay", styled(said, "very_casual"))
        assertEquals("USB kerak", styled("USB kerak.", "very_casual"))
    }
}
