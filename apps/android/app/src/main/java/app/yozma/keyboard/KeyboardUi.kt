package app.yozma.keyboard

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.ArrowForward
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.yozma.ui.Yozma
import app.yozma.ui.t
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlin.math.sin

/** Where a dictation from the keyboard stands, as the keyboard draws it. */
sealed class Voice {
    data object Idle : Voice()

    /** `handsFree` after a tap on the microphone; false while the space bar is held. */
    data class Listening(val handsFree: Boolean, val warning: String?) : Voice()

    data object Processing : Voice()
}

/** A line in the top bar: what just happened, with at most one thing to do about it. */
data class Note(val text: String, val action: String? = null, val onAction: (() -> Unit)? = null)

/** A long press's choices, drawn above the key that opened them. */
data class Choices(val key: Rect, val options: List<String>, val selected: Int)

/** What the keyboard shows. Changed only on the main thread, so Compose reads it directly. */
class KeyboardState {
    var language by mutableStateOf(KeyboardLanguage.UZ_LATN)
    var page by mutableStateOf(Page.LETTERS)
    val shift = Shift()
    /** Mirrors `shift.state`, which is plain Kotlin and so not observed by Compose. */
    var shiftState by mutableStateOf(Shift.State.OFF)
    var enter by mutableStateOf(EnterAction.NEWLINE)
    /** A password box: the microphone is off and nothing is learned. */
    var secret by mutableStateOf(false)
    var voice by mutableStateOf<Voice>(Voice.Idle)
    /** 0..1, the loudness the engine last reported while listening. */
    var level by mutableFloatStateOf(0f)
    var note by mutableStateOf<Note?>(null)
    var choices by mutableStateOf<Choices?>(null)
    /** The keyboard's width in pixels, for keeping a row of choices on screen. */
    var width by mutableFloatStateOf(0f)

    fun syncShift() {
        shiftState = shift.state
    }
}

/** What a touch on the keyboard asks of the service. Every call comes on the main thread. */
interface KeyboardActions {
    /** A letter, digit or sign, already in the case shift asked for. */
    fun type(text: String)

    fun backspace()

    /** Shift, the page keys, enter, the globe. */
    fun press(kind: KeyKind)

    /** The globe held: Android's list of keyboards. */
    fun pickKeyboard()

    fun mic()

    fun finishVoice()

    fun cancelVoice()

    fun spaceDown()

    /** `dx` is in pixels from where the finger came down. */
    fun spaceMove(dx: Float)

    fun spaceUp()

    /** The touch was taken away (the keyboard closed under the finger): no space, and listening ends. */
    fun spaceCancel()

    fun openApp()
}

private const val LONG_PRESS_MS = 380L
private const val REPEAT_START_MS = 400L
private const val REPEAT_EVERY_MS = 55L

/**
 * Yozma's keyboard: a bar with the microphone at the top right, the keys under it, and while a
 * dictation is under way a green panel over the keys with the voice, cancel and done. Drawn in
 * Yozma's own colours: paper keys on the site's paper-2, green for what acts, clay for the voice.
 */
@Composable
fun KeyboardView(state: KeyboardState, actions: KeyboardActions, modifier: Modifier = Modifier) {
    Box(modifier.fillMaxWidth().background(Yozma.Backdrop).onGloballyPositioned { state.width = it.size.width.toFloat() }) {
        Column(Modifier.fillMaxWidth().navigationBarsPadding().padding(horizontal = 3.dp).padding(bottom = 4.dp)) {
            TopBar(state, actions)
            Box(Modifier.fillMaxWidth()) {
                Keys(state, actions)
                if (state.voice != Voice.Idle) VoicePanel(state, actions, Modifier.matchParentSize())
            }
        }
        state.choices?.let { ChoicesPopup(it, state.width) }
    }
}

@Composable
private fun TopBar(state: KeyboardState, actions: KeyboardActions) {
    Row(
        Modifier.fillMaxWidth().height(48.dp).padding(horizontal = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val note = state.note
        if (note != null) {
            Text(
                note.text,
                style = Yozma.Small.copy(color = Yozma.Ink, fontSize = 14.sp),
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            if (note.action != null && note.onAction != null) {
                Spacer(Modifier.width(8.dp))
                Text(
                    note.action,
                    style = Yozma.Label.copy(color = Yozma.Green, fontSize = 14.sp),
                    modifier = Modifier
                        .clip(RoundedCornerShape(50))
                        .background(Yozma.GreenSoft)
                        .clickable(onClick = note.onAction)
                        .padding(horizontal = 14.dp, vertical = 8.dp),
                )
            }
        } else {
            // The name, which opens the app: the dictionary, snippets and settings live there.
            Text(
                "Yozma",
                style = Yozma.Label.copy(color = Yozma.Green, fontSize = 15.sp),
                modifier = Modifier
                    .clip(RoundedCornerShape(50))
                    .clickable(onClick = actions::openApp)
                    .padding(horizontal = 10.dp, vertical = 8.dp),
            )
            Spacer(Modifier.weight(1f))
        }
        Spacer(Modifier.width(8.dp))
        MicButton(state, actions)
    }
}

@Composable
private fun MicButton(state: KeyboardState, actions: KeyboardActions) {
    val listening = state.voice is Voice.Listening
    Box(
        Modifier
            .size(40.dp)
            .alpha(if (state.secret) 0.4f else 1f)
            .clip(CircleShape)
            .background(if (listening) Yozma.Clay else Yozma.Green)
            .clickable(onClick = actions::mic),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            if (listening) Icons.Filled.Check else KeyIcons.Mic,
            contentDescription = t(if (listening) "kb.done" else "kb.speak"),
            tint = Yozma.Cream,
            modifier = Modifier.size(22.dp),
        )
    }
}

@Composable
private fun Keys(state: KeyboardState, actions: KeyboardActions) {
    val rows = remember(state.language, state.page) { Layouts.rows(state.language, state.page) }
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(2.dp)) {
        for (row in rows) {
            Row(Modifier.fillMaxWidth().height(if (row.short) 40.dp else 50.dp)) {
                if (row.inset > 0f) Spacer(Modifier.weight(row.inset))
                for (key in row.keys) KeyCell(key, state, actions)
                if (row.inset > 0f) Spacer(Modifier.weight(row.inset))
            }
        }
    }
}

@Composable
private fun RowScope.KeyCell(key: Key, state: KeyboardState, actions: KeyboardActions) {
    var pressed by remember { mutableStateOf(false) }
    var bounds by remember { mutableStateOf(Rect.Zero) }
    val function = key.kind != KeyKind.CHAR && key.kind != KeyKind.SPACE
    val background = when {
        key.kind == KeyKind.ENTER -> if (pressed) Yozma.BarGreen else Yozma.Green
        key.kind == KeyKind.SHIFT && state.shiftState != Shift.State.OFF -> Yozma.GreenSoft
        pressed -> Yozma.LineStrong
        function -> Yozma.GreenSoft
        else -> Yozma.Paper
    }
    val shape = RoundedCornerShape(8.dp)
    Box(
        Modifier
            .weight(key.width)
            .fillMaxSize()
            .padding(horizontal = 2.5.dp, vertical = 3.dp)
            .onGloballyPositioned { bounds = it.boundsInRoot() }
            .clip(shape)
            .background(background)
            .border(1.dp, if (key.kind == KeyKind.ENTER) Yozma.Green else Yozma.Line, shape)
            // Keyed on the key alone: shift read when the finger lifts, so a fast second letter
            // is not lost when the first one turns shift off.
            .pointerInput(key) { keyGestures(key, state, actions, { bounds }) { pressed = it } },
        contentAlignment = Alignment.Center,
    ) {
        KeyFace(key, state.shiftState != Shift.State.OFF, state)
    }
}

@Composable
private fun KeyFace(key: Key, upper: Boolean, state: KeyboardState) {
    val ink = Yozma.Ink
    when (key.kind) {
        KeyKind.CHAR -> Text(key.label(upper), style = Yozma.Body.copy(fontSize = if (key.text.length > 1) 15.sp else 21.sp, color = ink))
        KeyKind.SPACE -> Row(verticalAlignment = Alignment.CenterVertically) {
            // The microphone on the space bar says that holding it listens.
            Icon(KeyIcons.Mic, contentDescription = null, tint = Yozma.Faint, modifier = Modifier.size(14.dp))
            Spacer(Modifier.width(4.dp))
            Text(key.text, style = Yozma.Small.copy(color = Yozma.Muted, fontSize = 13.sp), maxLines = 1)
        }
        KeyKind.SHIFT -> KeyIcon(
            if (state.shiftState == Shift.State.LOCKED) KeyIcons.CapsLock else KeyIcons.Shift,
            t("kb.shift"),
            if (state.shiftState == Shift.State.OFF) ink else Yozma.Green,
        )
        KeyKind.BACKSPACE -> KeyIcon(KeyIcons.Backspace, t("kb.delete"), ink)
        KeyKind.GLOBE -> KeyIcon(KeyIcons.Globe, t("kb.switch"), ink)
        KeyKind.ENTER -> KeyIcon(enterIcon(state.enter), t("kb.enter"), Yozma.Cream)
        KeyKind.SYMBOLS, KeyKind.MORE_SYMBOLS, KeyKind.LETTERS ->
            Text(key.text, style = Yozma.Label.copy(fontSize = 14.sp, color = ink), maxLines = 1)
    }
}

@Composable
private fun KeyIcon(icon: ImageVector, description: String, tint: Color) {
    Icon(icon, contentDescription = description, tint = tint, modifier = Modifier.size(22.dp))
}

private fun enterIcon(action: EnterAction): ImageVector = when (action) {
    EnterAction.NEWLINE -> KeyIcons.Return
    EnterAction.SEND -> Icons.AutoMirrored.Filled.Send
    EnterAction.SEARCH -> Icons.Filled.Search
    EnterAction.GO, EnterAction.NEXT -> Icons.AutoMirrored.Filled.ArrowForward
    EnterAction.PREVIOUS -> Icons.AutoMirrored.Filled.ArrowBack
    EnterAction.DONE -> Icons.Filled.Check
}

/**
 * One touch on a key. A letter goes in when the finger lifts; held, it offers its other letters
 * above it, and sliding picks one. Backspace repeats while held. The space bar's touch goes to the
 * service as it happens, since a hold there means listening. Nothing new starts while the voice
 * panel is up: that touch belongs to the panel.
 */
private suspend fun androidx.compose.ui.input.pointer.PointerInputScope.keyGestures(
    key: Key,
    state: KeyboardState,
    actions: KeyboardActions,
    bounds: () -> Rect,
    onPressed: (Boolean) -> Unit,
) {
    awaitEachGesture {
        val down = awaitFirstDown()
        if (state.voice != Voice.Idle) {
            waitForUpOrCancellation()
            return@awaitEachGesture
        }
        onPressed(true)
        try {
            when (key.kind) {
                KeyKind.SPACE -> {
                    actions.spaceDown()
                    var lifted = false
                    try {
                        while (true) {
                            val event = awaitPointerEvent()
                            val change = event.changes.firstOrNull { it.id == down.id } ?: break
                            if (!change.pressed) {
                                lifted = true
                                break
                            }
                            actions.spaceMove(change.position.x - down.position.x)
                            change.consume()
                        }
                    } finally {
                        if (lifted) actions.spaceUp() else actions.spaceCancel()
                    }
                }
                KeyKind.BACKSPACE -> {
                    actions.backspace()
                    var ended = withTimeoutOrNull(REPEAT_START_MS) { waitForUpOrCancellation(); true } != null
                    while (!ended) {
                        actions.backspace()
                        ended = withTimeoutOrNull(REPEAT_EVERY_MS) { waitForUpOrCancellation(); true } != null
                    }
                }
                KeyKind.CHAR -> {
                    val upper = state.shiftState != Shift.State.OFF
                    var up: PointerInputChange? = null
                    val quick = withTimeoutOrNull(LONG_PRESS_MS) { up = waitForUpOrCancellation(); true } != null
                    val options = key.alternatives(upper)
                    when {
                        quick -> if (up != null) actions.type(key.label(state.shiftState != Shift.State.OFF))
                        options.isEmpty() -> if (waitForUpOrCancellation() != null) actions.type(key.label(state.shiftState != Shift.State.OFF))
                        else -> {
                            val all = listOf(key.label(upper)) + options
                            // The first choice is the key's own sign, then its other letters.
                            val cell = bounds().width
                            var picked = if (all.size > 1) 1 else 0
                            state.choices = Choices(bounds(), all, picked)
                            val left = choicesLeft(bounds(), all.size, state.width)
                            while (true) {
                                val event = awaitPointerEvent()
                                val change = event.changes.firstOrNull { it.id == down.id } ?: break
                                if (!change.pressed) {
                                    actions.type(all[picked])
                                    break
                                }
                                change.consume()
                                val x = bounds().left + change.position.x - left
                                val next = (x / cell).toInt().coerceIn(0, all.size - 1)
                                if (next != picked) {
                                    picked = next
                                    state.choices = Choices(bounds(), all, picked)
                                }
                            }
                            state.choices = null
                        }
                    }
                }
                KeyKind.GLOBE -> {
                    // A tap goes to the next keyboard; held, Android's list of them.
                    var up: PointerInputChange? = null
                    val quick = withTimeoutOrNull(LONG_PRESS_MS) { up = waitForUpOrCancellation(); true } != null
                    if (!quick) {
                        actions.pickKeyboard()
                        waitForUpOrCancellation()
                    } else if (up != null) {
                        actions.press(KeyKind.GLOBE)
                    }
                }
                else -> if (waitForUpOrCancellation() != null) actions.press(key.kind)
            }
        } finally {
            onPressed(false)
            if (key.kind == KeyKind.CHAR) state.choices = null
        }
    }
}

/** Where the row of choices starts: over the key, moved left as far as it takes to stay on screen. */
private fun choicesLeft(key: Rect, count: Int, width: Float): Float {
    val span = key.width * count
    return if (width > 0f) key.left.coerceAtMost(width - span).coerceAtLeast(0f) else key.left
}

@Composable
private fun ChoicesPopup(choices: Choices, width: Float) {
    val density = LocalDensity.current
    val key = choices.key
    val cellHeight = key.height
    val left = choicesLeft(key, choices.options.size, width)
    val top = (key.top - cellHeight - with(density) { 6.dp.toPx() }).coerceAtLeast(0f)
    Row(
        Modifier
            .offset { IntOffset(left.roundToInt(), top.roundToInt()) }
            .clip(RoundedCornerShape(10.dp))
            .background(Yozma.Paper)
            .border(1.dp, Yozma.LineStrong, RoundedCornerShape(10.dp)),
    ) {
        choices.options.forEachIndexed { index, option ->
            Box(
                Modifier
                    .size(with(density) { key.width.toDp() }, with(density) { cellHeight.toDp() })
                    .background(if (index == choices.selected) Yozma.Green else Color.Transparent),
                contentAlignment = Alignment.Center,
            ) {
                Text(option, style = Yozma.Body.copy(fontSize = 21.sp, color = if (index == choices.selected) Yozma.Cream else Yozma.Ink))
            }
        }
    }
}

/** Over the keys while Yozma listens or writes: the voice in the middle, cancel and done at the top. */
@Composable
private fun VoicePanel(state: KeyboardState, actions: KeyboardActions, modifier: Modifier) {
    val voice = state.voice
    Box(
        modifier
            .clip(RoundedCornerShape(14.dp))
            .background(Yozma.BarGreen)
            // Swallows touches, so a tap on the panel never types the key under it.
            .pointerInput(Unit) { awaitEachGesture { awaitFirstDown().consume(); waitForUpOrCancellation() } },
    ) {
        val handsFree = voice is Voice.Listening && voice.handsFree
        if (handsFree) {
            RoundAction(Icons.Filled.Close, t("kb.cancel"), Yozma.Cream.copy(alpha = 0.16f), Yozma.Cream, actions::cancelVoice, Modifier.align(Alignment.TopStart))
            RoundAction(Icons.Filled.Check, t("kb.done"), Yozma.Cream, Yozma.Green, actions::finishVoice, Modifier.align(Alignment.TopEnd))
        }
        Column(Modifier.align(Alignment.Center), horizontalAlignment = Alignment.CenterHorizontally) {
            if (voice is Voice.Processing) Dots() else Waves(state.level)
            Spacer(Modifier.height(14.dp))
            val label = when (voice) {
                is Voice.Listening -> if (voice.handsFree) t("kb.listening") else t("kb.release")
                else -> t("kb.processing")
            }
            Text(label, style = Yozma.Label.copy(color = Yozma.Cream, fontSize = 15.sp))
            (voice as? Voice.Listening)?.warning?.let {
                Spacer(Modifier.height(6.dp))
                Text(it, style = Yozma.Small.copy(color = Yozma.Clay), maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

@Composable
private fun RoundAction(icon: ImageVector, description: String, background: Color, tint: Color, onClick: () -> Unit, modifier: Modifier) {
    Box(
        modifier
            .padding(12.dp)
            .size(44.dp)
            .clip(CircleShape)
            .background(background)
            .clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = description, tint = tint, modifier = Modifier.size(24.dp))
    }
}

/** Bars that follow the voice: taller as it gets louder, never quite still while listening. */
@Composable
private fun Waves(level: Float) {
    val phase by rememberInfiniteTransition(label = "waves").animateFloat(
        initialValue = 0f,
        targetValue = (2 * PI).toFloat(),
        animationSpec = infiniteRepeatable(tween(1_200, easing = LinearEasing)),
        label = "phase",
    )
    val loud = level.coerceIn(0f, 1f)
    Canvas(Modifier.width(150.dp).height(56.dp)) {
        val bars = 13
        val gap = size.width / bars
        val bar = gap * 0.42f
        for (i in 0 until bars) {
            // Highest in the middle, as a voice looks.
            val shape = 1f - abs(i - bars / 2) / (bars / 2f) * 0.6f
            val swing = 0.55f + 0.45f * sin(phase + i * 0.7f)
            val height = (size.height * (0.12f + 0.88f * loud * shape * swing)).coerceAtLeast(bar)
            drawRoundRect(
                color = if (i % 4 == 2) Yozma.Clay else Yozma.Cream,
                topLeft = Offset(i * gap + (gap - bar) / 2, (size.height - height) / 2),
                size = Size(bar, height),
                cornerRadius = CornerRadius(bar / 2, bar / 2),
            )
        }
    }
}

/** A row of dots that breathe while the words are being written. */
@Composable
private fun Dots() {
    val phase by rememberInfiniteTransition(label = "dots").animateFloat(
        initialValue = 0f,
        targetValue = 1f,
        animationSpec = infiniteRepeatable(tween(900, easing = LinearEasing), RepeatMode.Restart),
        label = "pulse",
    )
    Row(Modifier.height(56.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(7.dp)) {
        for (i in 0 until 7) {
            val wave = sin((phase - i / 7f) * 2 * PI).toFloat()
            val grown = 6.dp + (6 * (wave + 1) / 2).dp
            Box(Modifier.size(width = 6.dp, height = grown).clip(CircleShape).background(Yozma.Cream.copy(alpha = 0.6f + 0.4f * (wave + 1) / 2)))
        }
    }
}
