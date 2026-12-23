package app.yozma.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.yozma.core.DictionaryTerm
import app.yozma.core.FileHistoryItem
import app.yozma.core.HistoryItem
import app.yozma.core.InsightSummary
import app.yozma.core.NoteItem
import app.yozma.core.PhoneSettings
import app.yozma.core.SnippetItem

enum class Tab { HOME, DICTIONARY, SNIPPETS, NOTES, FILES }

/** What the tabs show, read from the local database off the main thread and swapped in at once. */
class Library {
    var history by mutableStateOf<List<HistoryItem>>(emptyList())
    var terms by mutableStateOf<List<DictionaryTerm>>(emptyList())
    var snippets by mutableStateOf<List<SnippetItem>>(emptyList())
    var notes by mutableStateOf<List<NoteItem>>(emptyList())
    /** Files and voice messages turned into text before, newest first. */
    var files by mutableStateOf<List<FileHistoryItem>>(emptyList())
    var insights by mutableStateOf<InsightSummary?>(null)
    var settings by mutableStateOf<PhoneSettings?>(null)
    var retention by mutableStateOf("month")

    class Snapshot(
        val history: List<HistoryItem>,
        val terms: List<DictionaryTerm>,
        val snippets: List<SnippetItem>,
        val notes: List<NoteItem>,
        val files: List<FileHistoryItem>,
        val insights: InsightSummary?,
        val settings: PhoneSettings,
        val retention: String,
    )

    fun take(snapshot: Snapshot) {
        history = snapshot.history
        terms = snapshot.terms
        snippets = snapshot.snippets
        notes = snapshot.notes
        files = snapshot.files
        insights = snapshot.insights
        settings = snapshot.settings
        retention = snapshot.retention
    }
}

/** What the tabs and settings ask the activity to do, beyond setup. */
interface LibraryActions {
    fun reload()
    fun copy(text: String)
    fun report(item: HistoryItem, expected: String)
    fun deleteHistoryItem(id: String)
    fun clearHistory()
    fun deleteFileHistoryItem(id: Long)
    fun clearFileHistory()
    fun setRetention(retention: String)
    fun addTerm(term: String, soundsLike: String)
    fun deleteTerm(term: String)
    fun saveSnippet(id: Long?, trigger: String, body: String)
    fun deleteSnippet(id: Long)
    /** `onSaved` gets the note's id, so a new note is created once and then updated. */
    fun saveNote(id: Long?, body: String, onSaved: (Long) -> Unit = {})
    fun deleteNote(id: Long)
    /** A note's reminder (ms since 1970, or null), its repeat ("daily", "weekly" or null), done tick and pin. */
    fun setNoteMeta(id: Long, remindAtMs: Long?, repeat: String?, done: Boolean, pinned: Boolean, onSaved: () -> Unit = {})
    /** A time said in the words, as a reminder on the phone's clock: its time and repeat, or null. */
    fun spokenReminder(text: String, onHeard: (Pair<Long, String?>?) -> Unit)
    fun openExactAlarmSettings()
    fun deleteAccount()
}
