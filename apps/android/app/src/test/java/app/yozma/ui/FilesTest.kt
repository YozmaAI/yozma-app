package app.yozma.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class FilesTest {
    @Test
    fun aKeptFileIsFoundByItsNameOrItsText() {
        assertTrue(fileMatches("Majlis.m4a", "Bugungi uçraşuv", ""))
        assertTrue(fileMatches("Majlis.m4a", "Bugungi uçraşuv", "majlis"))
        assertTrue(fileMatches("Majlis.m4a", "Bugungi uçraşuv", "  UÇRAŞUV "))
        assertFalse(fileMatches("Majlis.m4a", "Bugungi uçraşuv", "reklama"))
    }

    @Test
    fun aFilesLengthReadsLikeAPlayer() {
        assertEquals("1:15", clock(75))
        assertEquals("1:02:05", clock(3725))
    }
}
