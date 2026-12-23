package app.yozma.ui

import android.app.DatePickerDialog
import android.app.TimePickerDialog
import android.text.InputType
import android.view.View
import android.view.inputmethod.InputMethodManager
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.imePadding
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CheckboxDefaults
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextDecoration
import java.util.Calendar
import kotlinx.coroutines.delay
import android.view.Gravity
import android.widget.EditText
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.res.ResourcesCompat
import androidx.core.widget.doAfterTextChanged
import app.yozma.R
import app.yozma.core.NoteItem
import app.yozma.core.SnippetItem

@Composable
private fun Field(value: String, onChange: (String) -> Unit, label: String, singleLine: Boolean = true) {
    OutlinedTextField(
        value = value,
        onValueChange = onChange,
        label = { Text(label, style = Yozma.Small) },
        textStyle = Yozma.Body,
        singleLine = singleLine,
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(12.dp),
        colors = OutlinedTextFieldDefaults.colors(
            focusedBorderColor = Yozma.Green,
            unfocusedBorderColor = Yozma.LineStrong,
            cursorColor = Yozma.Green,
            focusedLabelColor = Yozma.Green,
            focusedContainerColor = Yozma.Paper,
            unfocusedContainerColor = Yozma.Paper,
        ),
    )
}

/** The photo heading each tab, as in the Hub, with what the tab is for. */
@Composable
private fun TabBanner(image: Int, title: String, body: String) {
    Spacer(Modifier.height(4.dp))
    Banner(image, title, body)
    Spacer(Modifier.height(14.dp))
}

/** A question with one text answer, in the app's colours. */
@Composable
fun TextDialog(
    title: String,
    hint: String,
    initial: String = "",
    confirm: String,
    note: String? = null,
    onDismiss: () -> Unit,
    onConfirm: (String) -> Unit,
) {
    var text by remember { mutableStateOf(initial) }
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = Yozma.Paper,
        title = { Text(title, style = Yozma.Heading) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Field(text, { text = it }, hint, singleLine = false)
                note?.let { Text(it, style = Yozma.Small) }
            }
        },
        confirmButton = { Text(confirm, style = Yozma.Label.copy(color = Yozma.Green), modifier = Modifier.clickable { onConfirm(text.trim()) }.padding(12.dp)) },
        dismissButton = { Text(t("common.cancel"), style = Yozma.Label.copy(color = Yozma.Muted), modifier = Modifier.clickable(onClick = onDismiss).padding(12.dp)) },
    )
}

@Composable
fun DictionaryTab(state: AppState, actions: Actions) {
    var term by remember { mutableStateOf("") }
    var heard by remember { mutableStateOf("") }
    // The ready-made list works inside and is never shown: only one's own and learned words are.
    val own = state.library.terms.filter { it.own }
    // The plan's cap on one's own words, when it has one. The server decides; this only explains.
    val limit = state.account?.dictionaryWords?.toInt()
    val full = limit != null && own.size >= limit

    LazyColumn(Modifier.fillMaxSize().padding(horizontal = 16.dp)) {
        item {
            TabBanner(R.drawable.art_banner_dictionary, t("tab.dictionary"), t("dict.explain"))
            // Free keeps 50 words of its own: the count is always in view there. Paid plans have none.
            if (limit != null) {
                Text(t("dict.count", own.size, limit), style = Yozma.Small, modifier = Modifier.padding(start = 4.dp, bottom = 8.dp))
            }
            if (full) {
                CardBox(Modifier.padding(bottom = 12.dp)) {
                    Text(t("dict.fullNote", limit ?: 0), style = Yozma.Body)
                    Spacer(Modifier.height(8.dp))
                    Text(
                        t("settings.plans"),
                        style = Yozma.Label.copy(color = Yozma.Green),
                        modifier = Modifier.clickable { actions.openUrl("https://yozma.app/#pricing") }.padding(vertical = 4.dp),
                    )
                }
            }
            CardBox {
                Field(term, { term = it }, t("dict.word"))
                Spacer(Modifier.height(8.dp))
                Field(heard, { heard = it }, t("dict.heard"))
                Spacer(Modifier.height(12.dp))
                PrimaryButton(t("dict.add")) {
                    if (term.isNotBlank()) {
                        actions.addTerm(term, heard)
                        term = ""
                        heard = ""
                    }
                }
            }
            Spacer(Modifier.height(16.dp))
            if (own.isEmpty()) Text(t("dict.none"), style = Yozma.Small, modifier = Modifier.padding(start = 4.dp, bottom = 8.dp))
        }
        items(own, key = { "own:" + it.term }) { entry ->
            CardBox(Modifier.padding(bottom = 8.dp), padding = 14.dp) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(entry.term, style = Yozma.Label)
                        if (entry.soundsLike.isNotEmpty()) Text(entry.soundsLike.joinToString(", "), style = Yozma.Small)
                    }
                    SmallAction(t("common.delete")) { actions.deleteTerm(entry.term) }
                }
            }
        }
        item { Spacer(Modifier.height(24.dp)) }
    }
}

@Composable
fun SnippetsTab(state: AppState, actions: Actions) {
    var editing by remember { mutableStateOf<SnippetItem?>(null) }
    var creating by remember { mutableStateOf(false) }

    LazyColumn(Modifier.fillMaxSize().padding(horizontal = 16.dp)) {
        item {
            TabBanner(R.drawable.art_banner_snippets, t("tab.snippets"), t("snip.explain"))
            PrimaryButton("+  " + t("snip.new")) { creating = true }
            Spacer(Modifier.height(16.dp))
            if (state.library.snippets.isEmpty()) Text(t("snip.none"), style = Yozma.Small, modifier = Modifier.padding(start = 4.dp))
        }
        items(state.library.snippets, key = { it.id }) { snippet ->
            CardBox(Modifier.padding(bottom = 10.dp), padding = 16.dp, onClick = { editing = snippet }) {
                Text(
                    snippet.trigger,
                    style = Yozma.Label.copy(color = Yozma.Green, fontSize = 14.sp),
                    modifier = Modifier
                        .clip(RoundedCornerShape(50))
                        .background(Yozma.GreenSoft)
                        .padding(horizontal = 12.dp, vertical = 5.dp),
                )
                Spacer(Modifier.height(10.dp))
                Text(snippet.body, style = Yozma.Body, maxLines = 3, overflow = TextOverflow.Ellipsis)
            }
        }
    }

    if (creating || editing != null) {
        SnippetDialog(
            snippet = editing,
            onDismiss = {
                creating = false
                editing = null
            },
            onDelete = editing?.let { current -> { actions.deleteSnippet(current.id); editing = null } },
        ) { trigger, body ->
            actions.saveSnippet(editing?.id, trigger, body)
            creating = false
            editing = null
        }
    }
}

@Composable
private fun SnippetDialog(snippet: SnippetItem?, onDismiss: () -> Unit, onDelete: (() -> Unit)?, onSave: (String, String) -> Unit) {
    var trigger by remember { mutableStateOf(snippet?.trigger.orEmpty()) }
    var body by remember { mutableStateOf(snippet?.body.orEmpty()) }
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = Yozma.Paper,
        title = { Text(if (snippet == null) t("snip.new") else t("snip.title"), style = Yozma.Heading) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Field(trigger, { trigger = it }, t("snip.trigger"))
                Field(body, { body = it }, t("snip.body"), singleLine = false)
                onDelete?.let { Text(t("common.delete"), style = Yozma.Label.copy(color = Yozma.Muted), modifier = Modifier.clickable(onClick = it).padding(vertical = 8.dp)) }
            }
        },
        confirmButton = {
            Text(
                t("common.save"),
                style = Yozma.Label.copy(color = Yozma.Green),
                modifier = Modifier.clickable { if (trigger.isNotBlank() && body.isNotBlank()) onSave(trigger, body) }.padding(12.dp),
            )
        },
        dismissButton = { Text(t("common.cancel"), style = Yozma.Label.copy(color = Yozma.Muted), modifier = Modifier.clickable(onClick = onDismiss).padding(12.dp)) },
    )
}

@Composable
fun NotesTab(state: AppState, actions: Actions) {
    var query by remember { mutableStateOf("") }
    val wanted = query.trim().lowercase()
    val found = state.library.notes.filter { wanted.isEmpty() || it.body.lowercase().contains(wanted) }
    // Open notes first, pinned on top as the core keeps them; ticked-off ones after.
    val shown = found.filter { !it.done } + found.filter { it.done }
    LazyColumn(Modifier.fillMaxSize().padding(horizontal = 16.dp)) {
        item {
            TabBanner(R.drawable.art_banner_notes, t("tab.notes"), t("notes.explain"))
            PrimaryButton("+  " + t("notes.new")) { state.creatingNote = true }
            Spacer(Modifier.height(16.dp))
            if (state.library.notes.isEmpty()) Text(t("notes.none"), style = Yozma.Small, modifier = Modifier.padding(start = 4.dp))
            if (state.library.notes.size > 3) {
                Field(query, { query = it }, t("notes.search"))
                Spacer(Modifier.height(12.dp))
                if (shown.isEmpty()) Text(t("notes.noMatch"), style = Yozma.Small, modifier = Modifier.padding(start = 4.dp))
            }
        }
        items(shown, key = { it.id }) { note ->
            CardBox(Modifier.padding(bottom = 10.dp), padding = 16.dp, onClick = { state.editingNote = note }) {
                Row(verticalAlignment = Alignment.Top) {
                    Column(Modifier.weight(1f)) {
                        if (note.pinned) Text(t("notes.pinned"), style = Yozma.Small.copy(color = Yozma.Green, fontSize = 12.sp))
                        Text(
                            note.body.ifBlank { t("notes.empty") },
                            style = if (note.done) Yozma.Body.copy(color = Yozma.Faint, textDecoration = TextDecoration.LineThrough) else Yozma.Body,
                            maxLines = 4,
                            overflow = TextOverflow.Ellipsis,
                        )
                        val remindAt = note.remindAtMs
                        if (remindAt != null && !note.done) {
                            Spacer(Modifier.height(6.dp))
                            val past = remindAt < System.currentTimeMillis() && note.repeat == null
                            Text(
                                if (past) t("notes.remindPast") else "⏰ " + reminderLabel(remindAt, note.repeat),
                                style = Yozma.Small.copy(color = if (past) Yozma.Faint else Yozma.Green),
                            )
                        }
                        Spacer(Modifier.height(8.dp))
                        Text("${I18n.day(note.updatedAtMs)}, ${timeOfDay(note.updatedAtMs)}", style = Yozma.Small.copy(color = Yozma.Faint))
                    }
                    Checkbox(
                        checked = note.done,
                        onCheckedChange = { actions.setNoteMeta(note.id, note.remindAtMs, note.repeat, it, note.pinned) },
                        colors = CheckboxDefaults.colors(checkedColor = Yozma.Green, uncheckedColor = Yozma.LineStrong),
                        modifier = Modifier.semantics { contentDescription = t("notes.done") },
                    )
                }
            }
        }
    }
}

/** "Today, 19:00", "Tomorrow, 09:00" or the date, and how often. */
fun reminderLabel(at: Long, repeat: String?): String {
    val day = Calendar.getInstance().apply { timeInMillis = at }
    val today = Calendar.getInstance()
    val tomorrow = Calendar.getInstance().apply { add(Calendar.DAY_OF_YEAR, 1) }
    fun same(a: Calendar, b: Calendar) = a.get(Calendar.YEAR) == b.get(Calendar.YEAR) && a.get(Calendar.DAY_OF_YEAR) == b.get(Calendar.DAY_OF_YEAR)
    val time = timeOfDay(at)
    val whenText = when {
        same(day, today) -> t("notes.remindToday", time)
        same(day, tomorrow) -> t("notes.remindTomorrow", time)
        else -> "${I18n.day(at)}, $time"
    }
    return when (repeat) {
        "daily" -> "$whenText · ${t("notes.repeatDaily")}"
        "weekly" -> "$whenText · ${t("notes.repeatWeekly")}"
        else -> whenText
    }
}

/** In an hour, this evening while it is still ahead, and tomorrow morning: keys with their times. */
private fun quickChoices(): List<Pair<String, Long>> {
    val now = Calendar.getInstance()
    val hour = (now.clone() as Calendar).apply {
        add(Calendar.HOUR_OF_DAY, 1)
        set(Calendar.SECOND, 0)
        set(Calendar.MILLISECOND, 0)
    }
    val evening = (now.clone() as Calendar).apply {
        set(Calendar.HOUR_OF_DAY, 19)
        set(Calendar.MINUTE, 0)
        set(Calendar.SECOND, 0)
        set(Calendar.MILLISECOND, 0)
    }
    val morning = (evening.clone() as Calendar).apply {
        add(Calendar.DAY_OF_YEAR, 1)
        set(Calendar.HOUR_OF_DAY, 9)
    }
    return buildList {
        add("notes.remindHour" to hour.timeInMillis)
        if (evening.timeInMillis - now.timeInMillis >= 30 * 60_000L) add("notes.remindEvening" to evening.timeInMillis)
        add("notes.remindMorning" to morning.timeInMillis)
    }
}

/** A small rounded choice; green when chosen. */
@Composable
private fun NoteChoice(text: String, chosen: Boolean = false, onClick: () -> Unit) {
    val shape = RoundedCornerShape(50)
    Text(
        text,
        style = Yozma.Small.copy(color = if (chosen) Yozma.Paper else Yozma.Ink),
        modifier = Modifier
            .padding(end = 8.dp, bottom = 8.dp)
            .clip(shape)
            .background(if (chosen) Yozma.Green else Yozma.Paper)
            .border(1.dp, if (chosen) Yozma.Green else Yozma.LineStrong, shape)
            .clickable(onClick = onClick)
            .padding(horizontal = 12.dp, vertical = 7.dp),
    )
}

/** The phone's own date, then time, picker; `onPicked` gets the moment chosen. */
private fun pickTime(context: android.content.Context, from: Long, onPicked: (Long) -> Unit) {
    val start = Calendar.getInstance().apply { timeInMillis = from }
    DatePickerDialog(context, { _, year, month, day ->
        TimePickerDialog(context, { _, hour, minute ->
            val at = Calendar.getInstance().apply {
                clear()
                set(year, month, day, hour, minute)
            }
            onPicked(at.timeInMillis)
        }, start.get(Calendar.HOUR_OF_DAY), start.get(Calendar.MINUTE), true).show()
    }, start.get(Calendar.YEAR), start.get(Calendar.MONTH), start.get(Calendar.DAY_OF_MONTH)).show()
}

/** A note's reminder, its repeat, done tick and pin, above the words. A time said in the words is offered. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun NoteMetaBar(
    remindAt: Long?,
    repeat: String?,
    done: Boolean,
    pinned: Boolean,
    heard: Pair<Long, String?>?,
    onChange: (Long?, String?, Boolean, Boolean) -> Unit,
    onDismissHeard: () -> Unit,
    /** Set while the phone may ring a reminder late: opens the page that lets it ring on time. */
    onExact: (() -> Unit)?,
) {
    val context = LocalContext.current
    Column(Modifier.padding(horizontal = 16.dp).padding(bottom = 8.dp)) {
        if (heard != null && remindAt == null) {
            Text(t("notes.heard", reminderLabel(heard.first, heard.second)), style = Yozma.Small)
            Spacer(Modifier.height(6.dp))
            FlowRow {
                NoteChoice(t("notes.useHeard"), chosen = true) { onChange(heard.first, heard.second, false, pinned) }
                NoteChoice("✕") { onDismissHeard() }
            }
        }
        if (remindAt == null) {
            FlowRow {
                quickChoices().forEach { (key, at) -> NoteChoice(t(key)) { onChange(at, null, done, pinned) } }
                NoteChoice(t("notes.remindPick")) { pickTime(context, System.currentTimeMillis() + 60 * 60_000L) { onChange(it, null, done, pinned) } }
            }
        } else {
            FlowRow {
                NoteChoice("⏰ " + reminderLabel(remindAt, null), chosen = true) { pickTime(context, remindAt) { onChange(it, repeat, done, pinned) } }
                NoteChoice(t("notes.remindOff")) { onChange(null, null, done, pinned) }
            }
            FlowRow {
                NoteChoice(t("notes.repeatNone"), chosen = repeat == null) { onChange(remindAt, null, done, pinned) }
                NoteChoice(t("notes.repeatDaily"), chosen = repeat == "daily") { onChange(remindAt, "daily", done, pinned) }
                NoteChoice(t("notes.repeatWeekly"), chosen = repeat == "weekly") { onChange(remindAt, "weekly", done, pinned) }
            }
            if (onExact != null) {
                Text(t("notes.late"), style = Yozma.Small)
                Spacer(Modifier.height(6.dp))
                FlowRow { NoteChoice(t("notes.exact")) { onExact() } }
            }
        }
        FlowRow {
            NoteChoice("✓ " + t("notes.done"), chosen = done) { onChange(remindAt, repeat, !done, pinned) }
            NoteChoice(t("notes.pin"), chosen = pinned) { onChange(remindAt, repeat, done, !pinned) }
        }
    }
}

/**
 * A note open for writing. The field is a platform EditText, like the one in onboarding, so the
 * floating button finds it and dictation works here as in any other app.
 */
@Composable
fun NoteEditor(state: AppState, actions: Actions, note: NoteItem?) {
    var body by remember(note?.id) { mutableStateOf(note?.body.orEmpty()) }
    // The id once the note exists, and what was last written, so saving twice changes nothing.
    var savedId by remember(note?.id) { mutableStateOf(note?.id) }
    var saved by remember(note?.id) { mutableStateOf(note?.body.orEmpty()) }
    var creating by remember(note?.id) { mutableStateOf(false) }
    // The reminder, repeat, done tick and pin as shown, and as last saved.
    val first = NoteMetaValue(note?.remindAtMs, note?.repeat, note?.done ?: false, note?.pinned ?: false)
    var meta by remember(note?.id) { mutableStateOf(first) }
    var savedMeta by remember(note?.id) { mutableStateOf(first) }
    var heard by remember(note?.id) { mutableStateOf<Pair<Long, String?>?>(null) }
    var dismissed by remember(note?.id) { mutableStateOf<Pair<Long, String?>?>(null) }
    // A time said in the words is read a moment after they stop changing, and only offered.
    LaunchedEffect(note?.id, body, meta.remindAt) {
        if (meta.remindAt != null || body.isBlank()) {
            heard = null
            return@LaunchedEffect
        }
        delay(400)
        actions.spokenReminder(body) { heard = it }
    }
    fun persistMeta(id: Long) {
        val wanted = meta
        if (wanted == savedMeta) return
        actions.setNoteMeta(id, wanted.remindAt, wanted.repeat, wanted.done, wanted.pinned) { savedMeta = wanted }
    }
    fun persist() {
        val text = body
        val id = savedId
        if (text == saved || (id == null && text.isBlank())) {
            if (id != null) persistMeta(id)
            return
        }
        // A new note still on its way: wait for its id rather than create a second one.
        if (id == null && creating) return
        if (id == null) creating = true
        actions.saveNote(id, text) { newId ->
            savedId = newId
            saved = text
            creating = false
            // Words typed while a new note was on its way to the database had to wait for its id.
            if (id == null && body != text) persist() else persistMeta(newId)
        }
    }
    DisposableEffect(note?.id) {
        state.onLeave = { persist() }
        onDispose { state.onLeave = null }
    }
    // The keyboard goes with the note, while its field is still there to let go of it.
    val view = LocalView.current
    val open = state.creatingNote || state.editingNote != null
    LaunchedEffect(open) {
        if (!open) view.context.getSystemService(InputMethodManager::class.java)?.hideSoftInputFromWindow(view.windowToken, 0)
    }
    // Asked again whenever the app comes back, as from the page where it is allowed.
    val context = LocalContext.current
    val exact = remember(state.tick) { app.yozma.Reminders.exact(context) }
    val cramped = cramped()
    // The field ends above the keyboard, so the line being written stays in view.
    Column(Modifier.fillMaxSize().background(Yozma.Backdrop).systemBarsPadding().imePadding()) {
        if (!cramped) TopBar(if (note == null) t("notes.new") else t("tab.notes"), onBack = { state.closeNote() }) {
            if (note != null) {
                SmallAction(t("common.delete")) {
                    state.onLeave = null
                    actions.deleteNote(note.id)
                    state.editingNote = null
                }
            }
            SmallAction(t("common.save")) { state.closeNote() }
        }
        if (!cramped) NoteMetaBar(
            remindAt = meta.remindAt,
            repeat = meta.repeat,
            done = meta.done,
            pinned = meta.pinned,
            heard = heard?.takeIf { it != dismissed },
            onChange = { remindAt, repeat, done, pinned -> meta = NoteMetaValue(remindAt, if (remindAt == null) null else repeat, done, pinned) },
            onDismissHeard = { dismissed = heard },
            onExact = if (exact) null else ({ actions.openExactAlarmSettings() }),
        )
        AndroidView(
            factory = { context ->
                EditText(context).apply {
                    // Each note's field is its own to the keyboard: what was said for one never goes into another.
                    id = View.generateViewId()
                    // Sentences start with a capital, as in the phone's own notes.
                    inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
                    gravity = Gravity.TOP or Gravity.START
                    background = null
                    textSize = 17f
                    setTextColor(Yozma.Ink.toArgb())
                    typeface = ResourcesCompat.getFont(context, R.font.onest_regular)
                    hint = t("notes.hint")
                    setText(body)
                    doAfterTextChanged { body = it?.toString().orEmpty() }
                    // A new note is there to be written: the keyboard comes at once. Asked again once the
                    // field is on screen, since before that Android gives it no focus.
                    if (note == null) post {
                        requestFocus()
                        context.getSystemService(InputMethodManager::class.java)?.showSoftInput(this, InputMethodManager.SHOW_IMPLICIT)
                    }
                }
            },
            modifier = Modifier
                .padding(horizontal = 16.dp)
                .padding(bottom = if (cramped) 4.dp else 16.dp)
                .fillMaxWidth()
                .weight(1f)
                .clip(RoundedCornerShape(16.dp))
                .background(Yozma.Paper)
                .border(1.dp, Yozma.Line, RoundedCornerShape(16.dp))
                .padding(horizontal = 16.dp, vertical = if (cramped) 4.dp else 16.dp),
        )
    }
}

/** What a note has besides its words, as the editor holds it. */
private data class NoteMetaValue(val remindAt: Long?, val repeat: String?, val done: Boolean, val pinned: Boolean)
