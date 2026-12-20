package app.yozma.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.yozma.R
import app.yozma.core.FileHistoryItem

/** 75 → "1:15", 3725 → "1:02:05": how far into a file the reading is. */
fun clock(seconds: Long): String {
    val whole = seconds.coerceAtLeast(0)
    val hours = whole / 3600
    val minutes = (whole % 3600) / 60
    val rest = (whole % 60).toString().padStart(2, '0')
    return if (hours > 0) "$hours:${minutes.toString().padStart(2, '0')}:$rest" else "$minutes:$rest"
}

/** Whole minutes, rounded up, so a few seconds left never read as none. */
fun minutesUp(seconds: Long): Long = (seconds.coerceAtLeast(0) + 59) / 60

/** Whether a kept file fits what was typed in the search: its name or its text, any case. */
fun fileMatches(name: String, text: String, query: String): Boolean {
    val wanted = query.trim()
    return wanted.isEmpty() || name.contains(wanted, ignoreCase = true) || text.contains(wanted, ignoreCase = true)
}

/** What a kept file is called: its own name, or "Voice message" when the sharing app gave none. */
fun fileTitle(name: String): String = name.trim().ifEmpty { t("files.untitled") }

/** What to say when a file did not become text. A stop the person asked for says nothing. */
fun fileMessage(failed: FileStage.Failed): String? = when (failed.code) {
    "cancelled" -> null
    "too_long" -> t("files.err.tooLong", minutesUp(failed.seconds), failed.left / 60)
    "plan" -> t("files.locked")
    "quota" -> t("files.err.quota")
    "unsupported" -> t("files.err.unsupported")
    "broken" -> t("files.err.broken")
    "empty" -> t("files.err.empty")
    "offline" -> t("files.err.offline")
    "signed_out" -> t("files.err.signedOut")
    "busy" -> t("files.err.busy")
    else -> t("files.err.failed")
}

/**
 * Files and voice messages to text, Plus and Pro. A file comes from the picker here, or from
 * another app's share sheet: in Telegram, a voice message's Share, then Yozma. The phone decodes
 * it, the core cuts it into parts of at most five minutes and sends them. The audio is not kept;
 * the text is, in the history under the card, for as long as the privacy setting keeps dictations.
 */
@Composable
fun FilesTab(state: AppState, actions: Actions) {
    val account = state.account
    // The server decides; this only explains, and leaves the page open when it does not say.
    val locked = account?.files == false
    val left = account?.fileSecondsLeft?.toLong()
    val stage = state.file

    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp)) {
        Spacer(Modifier.height(4.dp))
        Banner(R.drawable.art_banner_notes, t("tab.files"), t("files.intro"))
        Spacer(Modifier.height(14.dp))
        if (locked) {
            CardBox {
                Text(t("files.locked"), style = Yozma.Body)
                Spacer(Modifier.height(8.dp))
                PlansLink(actions)
            }
            return@Column
        }
        if (left != null) {
            Text(t("files.left", minutesUp(left)), style = Yozma.Small, modifier = Modifier.padding(start = 4.dp, bottom = 8.dp))
        }
        (stage as? FileStage.Failed)?.let { failed ->
            fileMessage(failed)?.let { message ->
                CardBox(Modifier.padding(bottom = 12.dp)) {
                    Text(message, style = Yozma.Body)
                    if (failed.code in listOf("plan", "quota", "too_long")) {
                        Spacer(Modifier.height(8.dp))
                        PlansLink(actions)
                    }
                }
            }
        }
        when (stage) {
            is FileStage.Busy -> CardBox {
                Text(
                    if (stage.stage == "sending") t("files.sending", stage.part, stage.parts) else t("files.reading", clock(stage.seconds)),
                    style = Yozma.Body,
                )
                if (stage.stage == "sending" && stage.parts > 0) {
                    Spacer(Modifier.height(10.dp))
                    Meter((stage.part - 1).toFloat() / stage.parts, Yozma.Line, Yozma.Green)
                }
                Spacer(Modifier.height(12.dp))
                SecondaryButton(t("files.cancel")) { actions.cancelFile() }
            }
            is FileStage.Done -> Result(stage.text, partial = false, state, actions)
            is FileStage.Failed -> if (stage.text.isNotBlank()) Result(stage.text, partial = true, state, actions) else Pick(actions)
            FileStage.Idle -> Pick(actions)
        }
        FileHistory(state, actions)
        Spacer(Modifier.height(24.dp))
    }
}

/** The files turned into text before, by day, newest first, with a search once there are any. */
@Composable
private fun FileHistory(state: AppState, actions: Actions) {
    val files = state.library.files
    var query by rememberSaveable { mutableStateOf("") }
    var confirmClear by remember { mutableStateOf(false) }
    val shown = files.filter { fileMatches(it.name, it.text, query) }

    Spacer(Modifier.height(20.dp))
    Row(Modifier.fillMaxWidth().padding(start = 4.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(t("files.history"), style = Yozma.Heading, modifier = Modifier.weight(1f))
        if (files.isNotEmpty()) SmallAction(t("confirm.clear.action")) { confirmClear = true }
    }
    if (files.isEmpty()) {
        CardBox(Modifier.padding(top = 8.dp)) {
            Text(if (state.library.retention == "never") t("files.historyOff") else t("files.historyEmpty"), style = Yozma.Small)
        }
        return
    }
    OutlinedTextField(
        value = query,
        onValueChange = { query = it },
        placeholder = { Text(t("files.search"), style = Yozma.Small) },
        textStyle = Yozma.Body,
        singleLine = true,
        modifier = Modifier.fillMaxWidth().padding(top = 8.dp),
        shape = RoundedCornerShape(12.dp),
        colors = OutlinedTextFieldDefaults.colors(
            focusedBorderColor = Yozma.Green,
            unfocusedBorderColor = Yozma.LineStrong,
            cursorColor = Yozma.Green,
            focusedContainerColor = Yozma.Paper,
            unfocusedContainerColor = Yozma.Paper,
        ),
    )
    if (shown.isEmpty()) {
        Text(t("files.noMatch"), style = Yozma.Small, modifier = Modifier.padding(start = 4.dp, top = 14.dp))
    }
    shown.groupBy { I18n.day(it.createdAtMs.toLong()) }.forEach { (day, items) ->
        Text(day.uppercase(), style = Yozma.Overline, modifier = Modifier.padding(start = 4.dp, top = 14.dp, bottom = 8.dp))
        items.forEach { item -> FileHistoryRow(item, state, actions) }
    }

    if (confirmClear) {
        AlertDialog(
            onDismissRequest = { confirmClear = false },
            containerColor = Yozma.Paper,
            title = { Text(t("files.clear.title"), style = Yozma.Heading) },
            text = { Text(t("files.clear.body"), style = Yozma.Body) },
            confirmButton = {
                Text(
                    t("confirm.clear.action"),
                    style = Yozma.Label.copy(color = Yozma.Green),
                    modifier = Modifier.clickable {
                        actions.clearFileHistory()
                        confirmClear = false
                    }.padding(12.dp),
                )
            },
            dismissButton = {
                Text(t("common.cancel"), style = Yozma.Label.copy(color = Yozma.Muted), modifier = Modifier.clickable { confirmClear = false }.padding(12.dp))
            },
        )
    }
}

/** One kept file: a few lines of its text, opened whole with a tap. */
@Composable
private fun FileHistoryRow(item: FileHistoryItem, state: AppState, actions: Actions) {
    var open by remember(item.id) { mutableStateOf(false) }
    CardBox(Modifier.padding(bottom = 10.dp), padding = 16.dp) {
        Text(fileTitle(item.name), style = Yozma.Label, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Spacer(Modifier.height(4.dp))
        if (open) {
            SelectionContainer { Text(item.text, style = Yozma.Body, modifier = Modifier.clickable { open = false }) }
        } else {
            Text(item.text, style = Yozma.Body, maxLines = 3, overflow = TextOverflow.Ellipsis, modifier = Modifier.clickable { open = true })
        }
        Spacer(Modifier.height(10.dp))
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                "${timeOfDay(item.createdAtMs.toLong())} · ${clock(item.seconds.toLong())}",
                style = Yozma.Small.copy(color = Yozma.Faint),
                modifier = Modifier.weight(1f),
            )
            SmallAction(t("files.copy")) {
                actions.copy(item.text)
                state.toast = t("files.copied")
            }
            SmallAction(t("files.share")) { actions.shareText(item.text) }
            SmallAction(t("common.delete")) { actions.deleteFileHistoryItem(item.id) }
        }
    }
}

@Composable
private fun Pick(actions: Actions) {
    CardBox {
        Text(t("files.how"), style = Yozma.Body)
        Spacer(Modifier.height(6.dp))
        Text(t("files.kinds"), style = Yozma.Small)
        Spacer(Modifier.height(14.dp))
        PrimaryButton(t("files.pick")) { actions.pickAudioFile() }
    }
}

@Composable
private fun Result(text: String, partial: Boolean, state: AppState, actions: Actions) {
    CardBox {
        if (partial) {
            Text(t("files.partial"), style = Yozma.Small)
            Spacer(Modifier.height(6.dp))
        }
        SelectionContainer { Text(text, style = Yozma.Body) }
        Spacer(Modifier.height(14.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            PrimaryButton(t("files.copy"), Modifier.weight(1f)) {
                actions.copy(text)
                state.toast = t("files.copied")
            }
            SecondaryButton(t("files.share"), Modifier.weight(1f)) { actions.shareText(text) }
        }
        Spacer(Modifier.height(6.dp))
        Text(
            t("files.another"),
            style = Yozma.Label.copy(color = Yozma.Green),
            modifier = Modifier.clickable { state.file = FileStage.Idle }.padding(vertical = 8.dp),
        )
    }
}

@Composable
private fun PlansLink(actions: Actions) {
    Text(
        t("settings.plans"),
        style = Yozma.Label.copy(color = Yozma.Green),
        modifier = Modifier.clickable { actions.openUrl("https://yozma.app/#pricing") }.padding(vertical = 4.dp),
    )
}
