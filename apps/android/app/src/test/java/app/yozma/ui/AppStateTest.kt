package app.yozma.ui

import android.content.SharedPreferences
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test
import java.lang.reflect.Proxy

/** The way out of an open note: it must never cost the words in it. */
class AppStateTest {
    /** Settings that keep nothing and answer with the default: notes do not need them. */
    private val prefs = Proxy.newProxyInstance(javaClass.classLoader, arrayOf(SharedPreferences::class.java)) { _, method, args ->
        if (method.name.startsWith("get")) args?.getOrNull(1) else null
    } as SharedPreferences

    private val state = AppState(prefs, "test")

    @Test
    fun closingANoteKeepsItsWordsFirst() {
        val steps = mutableListOf<String>()
        state.creatingNote = true
        // The editor saves here; it has to be asked while the note is still open.
        state.onLeave = { steps += if (state.creatingNote) "saved while open" else "saved too late" }
        state.closeNote()
        assertEquals(listOf("saved while open"), steps)
        assertFalse(state.creatingNote)
        assertEquals(null, state.editingNote)
    }

    @Test
    fun aDeletedNoteIsNotSavedAgain() {
        var saved = 0
        state.creatingNote = true
        state.onLeave = { saved++ }
        // What the editor's Delete does before it closes.
        state.onLeave = null
        state.closeNote()
        assertEquals(0, saved)
    }
}
