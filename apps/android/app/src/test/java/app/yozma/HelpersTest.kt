package app.yozma

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class HelpersTest {
    @Test
    fun dictatedTextIsSpacedFromWhatIsAlreadyThere() {
        val space = YozmaAccessibilityService.Companion::withSpace
        assertEquals("salom", space("", 0, "salom"))
        assertEquals(" dunyo", space("salom", 5, "dunyo"))
        assertEquals("dunyo", space("salom ", 6, "dunyo"))
        // Punctuation sticks to the word before it.
        assertEquals(", dedi", space("salom", 5, ", dedi"))
        assertEquals("!", space("salom", 5, "!"))
        // In the middle of a line, after a newline, nothing is added.
        assertEquals("yangi", space("bir\n", 4, "yangi"))
    }

    @Test
    fun updatesComeOnlyFromTheSite() {
        assertTrue(Updates.acceptable("https://yozma.app/download/Yozma.apk"))
        assertFalse(Updates.acceptable("http://yozma.app/download/Yozma.apk"))
        assertFalse(Updates.acceptable("https://yozma.app.evil.example/Yozma.apk"))
        assertFalse(Updates.acceptable("https://evil.example/yozma.app/Yozma.apk"))
        assertFalse(Updates.acceptable("https://yozma.app@evil.example/Yozma.apk"))
        assertFalse(Updates.acceptable("https://yozma.app:8443/download/Yozma.apk"))
        assertFalse(Updates.acceptable("https://yozma.app/download/Yozma.exe"))
        assertFalse(Updates.acceptable("not a url"))
    }
}
