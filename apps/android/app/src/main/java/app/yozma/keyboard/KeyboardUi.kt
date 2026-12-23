package app.yozma.keyboard

import android.content.res.Configuration
import android.os.SystemClock
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.navigationBars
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
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.shadow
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
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.yozma.R
import app.yozma.ui.Yozma
import app.yozma.ui.t
import kotlinx.coroutines.delay
import kotlin.math.PI
import kotlin.math.exp
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlin.random.Random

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
data class Choices(val key: Rect, val row: ChoiceRow, val selected: Int)

/**
 * The letter under the finger, drawn larger above its key. `released` once the finger is up: it stays
 * a moment longer, since a quick tap is over before the eye has seen it. `more` when a hold gives others.
 */
data class Preview(val key: Rect, val text: String, val more: Boolean, val released: Boolean = false)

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
    var preview by mutableStateOf<Preview?>(null)
    /** The space bar says it can be held to speak: until the person has done it a few times. */
    var teachHold by mutableStateOf(false)
    /** The globe was just tapped: the space bar names the new language instead. */
    var languageChanged by mutableStateOf(false)
    /** Words this person typed before that fit the word at the cursor, the likeliest first. */
    var suggestions by mutableStateOf<List<String>>(emptyList())
    var recentEmoji by mutableStateOf<List<String>>(emptyList())
    /** Texts copied while the keyboard was about, the newest first. Kept in memory only. */
    var clips by mutableStateOf<List<String>>(emptyList())
    /** Pixels the phone's own bar takes at the bottom: its back and keyboard buttons sit there. */
    var bottomInset by mutableIntStateOf(0)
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

    /** A key went down: a light buzz under the finger, if the person has it on. */
    fun tick()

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

    /** A suggestion tapped: it takes the place of the word being typed, with a space after it. */
    fun pickSuggestion(word: String)

    /** A suggestion held: it is not offered again. */
    fun hideSuggestion(word: String)

    fun typeEmoji(text: String)

    /** A copied text tapped in the clipboard panel. */
    fun paste(text: String)

    fun openSettings()

    /** Backspace swiped left: this many whole words back are marked, 0 for none. */
    fun selectWordsBack(count: Int)

    /** The swipe ended: the marked words go when `delete`, otherwise the cursor goes back. */
    fun endWordSwipe(delete: Boolean)
}

/**
 * The keyboard's colours, in Yozma's own brand: warm paper keys on the site's cream in light, cream
 * letters on deep green in dark, and Yozma green for what acts (enter, the microphone, done). The
 * layout and proportions follow Gboard; the colours are ours, whatever the wallpaper.
 */
@Immutable
data class KeyColors(
    val backdrop: Color,
    val key: Color,
    val keyPressed: Color,
    val function: Color,
    val functionPressed: Color,
    val shadow: Color,
    val ink: Color,
    val muted: Color,
    val accent: Color,
    val accentPressed: Color,
    val onAccent: Color,
    val accentSoft: Color,
    val warning: Color,
)

private val Light = KeyColors(
    backdrop = Color(0xFFEDE9DF),
    key = Yozma.Paper,
    keyPressed = Color(0xFFE3DED2),
    function = Color(0xFFD9E2DA),
    functionPressed = Color(0xFFC5D3C8),
    shadow = Color(0x26000000),
    ink = Yozma.Ink,
    muted = Yozma.Muted,
    accent = Yozma.Green,
    accentPressed = Yozma.BarGreen,
    onAccent = Yozma.Cream,
    accentSoft = Color(0xFFDCE7DF),
    warning = Color(0xFFB4532F),
)

private val Dark = KeyColors(
    backdrop = Color(0xFF0F1813),
    key = Color(0xFF26322B),
    keyPressed = Color(0xFF34443A),
    function = Color(0xFF183A2A),
    functionPressed = Color(0xFF22503A),
    shadow = Color(0x66000000),
    ink = Color(0xFFF3EFE6),
    muted = Color(0xFFA9B4AC),
    accent = Color(0xFF2E6E50),
    accentPressed = Color(0xFF245A41),
    onAccent = Yozma.Cream,
    accentSoft = Color(0xFF1D3C2D),
    warning = Color(0xFFE48A66),
)

@Composable
fun keyColors(): KeyColors = if (isSystemInDarkTheme()) Dark else Light

private const val LONG_PRESS_MS = 380L
internal const val REPEAT_START_MS = 400L
internal const val REPEAT_EVERY_MS = 55L
/** How long a letter stays above its key after the finger is up. */
private const val PREVIEW_LINGER_MS = 110L

/** The least room one of a long press's choices takes, however narrow its key. */
private val CHOICE_WIDTH = 44.dp

/**
 * The heights of the bar and of a row of keys. Lower when the phone lies on its side, as on Gboard:
 * at full height the keyboard would leave no room there for the words being typed.
 */
@Immutable
private data class KeyHeights(val bar: Dp, val row: Dp, val short: Dp) {
    /** Four rows of keys: the emoji and clipboard panels take the same room, so nothing jumps. */
    val keys: Dp get() = row * 4
}

private val Upright = KeyHeights(bar = 48.dp, row = 54.dp, short = 42.dp)
private val Sideways = KeyHeights(bar = 40.dp, row = 40.dp, short = 34.dp)

@Composable
private fun keyHeights(): KeyHeights =
    if (LocalConfiguration.current.orientation == Configuration.ORIENTATION_LANDSCAPE) Sideways else Upright

private val LetterShape = RoundedCornerShape(8.dp)
private val FunctionShape = RoundedCornerShape(12.dp)
private val PillShape = RoundedCornerShape(50)
private val BubbleShape = RoundedCornerShape(16.dp)

/**
 * Yozma's keyboard: a bar with the microphone at the top right and the keys under it. While a
 * dictation is under way, one calm panel covers both, with the voice in the middle and, when the
 * microphone was tapped, cancel on the left and done on the right: one check mark, nowhere else.
 */
@Composable
fun KeyboardView(state: KeyboardState, actions: KeyboardActions, modifier: Modifier = Modifier) {
    val colors = keyColors()
    Box(modifier.fillMaxWidth().background(colors.backdrop).onGloballyPositioned { state.width = it.size.width.toFloat() }) {
        // The phone's bar at the bottom carries its own back and keyboard buttons: the keys end above
        // it, as on Gboard, and only the colour runs under it.
        val density = LocalDensity.current
        val bottom = with(density) { maxOf(state.bottomInset, WindowInsets.navigationBars.getBottom(density)).toDp() }
        Box(Modifier.fillMaxWidth().padding(horizontal = 4.dp).padding(bottom = bottom + 6.dp)) {
            Column(Modifier.fillMaxWidth()) {
                TopBar(state, actions, colors)
                Keys(state, actions, colors)
            }
            // The last voice that was shown, so the panel fades out with what it said, not blank.
            val last = remember { arrayOf<Voice>(Voice.Listening(handsFree = false, warning = null)) }
            if (state.voice != Voice.Idle) last[0] = state.voice
            val shown = last[0]
            AnimatedVisibility(
                visible = state.voice != Voice.Idle,
                enter = fadeIn(tween(120)),
                exit = fadeOut(tween(180)),
                modifier = Modifier.matchParentSize(),
            ) {
                VoicePanel(shown, state, actions, colors)
            }
        }
        state.preview?.let { preview ->
            KeyPreview(preview, state.width, colors)
            if (preview.released) {
                LaunchedEffect(preview) {
                    delay(PREVIEW_LINGER_MS)
                    if (state.preview == preview) state.preview = null
                }
            }
        }
        state.choices?.let { choices ->
            // The other keys step back while one of the choices is being picked.
            Box(Modifier.matchParentSize().background(colors.backdrop.copy(alpha = 0.6f)))
            ChoicesPopup(choices, colors)
        }
    }
}

/**
 * The bar over the keys, as on Gboard: Yozma's mark on the left (it opens the app), then emoji,
 * the clipboard and settings, and the microphone on the right. While a word is typed, its
 * suggestions take the middle; a note about a dictation takes it while it matters.
 */
@Composable
private fun TopBar(state: KeyboardState, actions: KeyboardActions, colors: KeyColors) {
    Row(
        Modifier.fillMaxWidth().height(keyHeights().bar).padding(horizontal = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Image(
            painterResource(R.mipmap.ic_launcher),
            contentDescription = "Yozma",
            modifier = Modifier
                .padding(start = 4.dp, end = 6.dp)
                .size(30.dp)
                .clip(RoundedCornerShape(9.dp))
                .clickable(onClick = actions::openApp),
        )
        val note = state.note
        when {
            note != null -> {
                Text(
                    note.text,
                    style = Yozma.Small.copy(color = colors.ink, fontSize = 14.sp),
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f).padding(start = 4.dp),
                )
                if (note.action != null && note.onAction != null) {
                    Spacer(Modifier.width(8.dp))
                    Text(
                        note.action,
                        style = Yozma.Label.copy(color = colors.accent, fontSize = 14.sp),
                        modifier = Modifier
                            .clip(PillShape)
                            .background(colors.accentSoft)
                            .clickable(onClick = note.onAction)
                            .padding(horizontal = 14.dp, vertical = 7.dp),
                    )
                }
            }
            state.suggestions.isNotEmpty() -> Suggestions(state.suggestions, actions, colors, Modifier.weight(1f))
            else -> Row(Modifier.weight(1f), horizontalArrangement = Arrangement.SpaceEvenly, verticalAlignment = Alignment.CenterVertically) {
                ToolButton(KeyIcons.Smile, t("kb.emoji"), colors, state.page == Page.EMOJI) {
                    actions.press(if (state.page == Page.EMOJI) KeyKind.LETTERS else KeyKind.COMMA_EMOJI)
                }
                ToolButton(KeyIcons.Clipboard, t("kb.clipboard"), colors, state.page == Page.CLIPBOARD) {
                    actions.press(if (state.page == Page.CLIPBOARD) KeyKind.LETTERS else KeyKind.CLIPBOARD)
                }
                ToolButton(Icons.Filled.Settings, t("kb.settings"), colors, false, actions::openSettings)
            }
        }
        Spacer(Modifier.width(6.dp))
        MicButton(state, actions, colors)
    }
}

@Composable
private fun ToolButton(icon: ImageVector, description: String, colors: KeyColors, active: Boolean, onClick: () -> Unit) {
    Box(
        Modifier
            .size(40.dp)
            .clip(CircleShape)
            .background(if (active) colors.function else Color.Transparent)
            .clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = description, tint = colors.muted, modifier = Modifier.size(22.dp))
    }
}

/** Up to three words over the keys, the likeliest in the middle, as on Gboard. Held, one goes for good. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Suggestions(words: List<String>, actions: KeyboardActions, colors: KeyColors, modifier: Modifier) {
    val order = when (words.size) {
        3 -> listOf(words[1], words[0], words[2])
        else -> words
    }
    val best = words.first()
    Row(modifier.height(40.dp), verticalAlignment = Alignment.CenterVertically) {
        order.forEachIndexed { index, word ->
            if (index > 0) Box(Modifier.width(1.dp).height(20.dp).background(colors.muted.copy(alpha = 0.3f)))
            Box(
                Modifier
                    .weight(1f)
                    .fillMaxSize()
                    .clip(RoundedCornerShape(8.dp))
                    .combinedClickable(onLongClick = { actions.hideSuggestion(word) }) { actions.pickSuggestion(word) },
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    word,
                    style = Yozma.Body.copy(color = colors.ink, fontSize = 16.sp, fontWeight = if (word == best) FontWeight.SemiBold else FontWeight.Normal),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

@Composable
private fun MicButton(state: KeyboardState, actions: KeyboardActions, colors: KeyColors) {
    Box(
        Modifier
            .size(40.dp)
            .alpha(if (state.secret) 0.4f else 1f)
            .clip(CircleShape)
            .background(colors.accent)
            .clickable(onClick = actions::mic),
        contentAlignment = Alignment.Center,
    ) {
        Icon(KeyIcons.Mic, contentDescription = t("kb.speak"), tint = colors.onAccent, modifier = Modifier.size(21.dp))
    }
}

@Composable
private fun Keys(state: KeyboardState, actions: KeyboardActions, colors: KeyColors) {
    val heights = keyHeights()
    if (state.page == Page.EMOJI) {
        EmojiPanel(state, actions, colors, Modifier.fillMaxWidth().height(heights.keys))
        return
    }
    if (state.page == Page.CLIPBOARD) {
        ClipboardPanel(state, actions, colors, Modifier.fillMaxWidth().height(heights.keys))
        return
    }
    val rows = remember(state.language, state.page) { Layouts.rows(state.language, state.page) }
    Column(Modifier.fillMaxWidth()) {
        for (row in rows) {
            Row(Modifier.fillMaxWidth().height(if (row.short) heights.short else heights.row)) {
                if (row.inset > 0f) Spacer(Modifier.weight(row.inset))
                for (key in row.keys) KeyCell(key, state, actions, colors)
                if (row.inset > 0f) Spacer(Modifier.weight(row.inset))
            }
        }
    }
}

@Composable
private fun RowScope.KeyCell(key: Key, state: KeyboardState, actions: KeyboardActions, colors: KeyColors) {
    var pressed by remember { mutableStateOf(false) }
    var bounds by remember { mutableStateOf(Rect.Zero) }
    // The whole cell, gaps included, takes the touch: a finger between two keys still types.
    var cellLeft by remember { mutableFloatStateOf(0f) }
    // As on Gboard: the bottom row's period sits with the function keys.
    val function = key.kind != KeyKind.CHAR && key.kind != KeyKind.SPACE || key.kind == KeyKind.CHAR && key.text == "." && key.more.isNotEmpty()
    val shape = when (key.kind) {
        KeyKind.ENTER, KeyKind.SYMBOLS, KeyKind.LETTERS, KeyKind.MORE_SYMBOLS -> PillShape
        KeyKind.CHAR, KeyKind.SPACE -> LetterShape
        else -> FunctionShape
    }
    val background = when {
        key.kind == KeyKind.ENTER -> if (pressed) colors.accentPressed else colors.accent
        key.kind == KeyKind.SHIFT && state.shiftState != Shift.State.OFF -> if (pressed) colors.functionPressed else colors.accentSoft
        function -> if (pressed) colors.functionPressed else colors.function
        // The bubble above says which letter; the key itself turns green, so the press is seen there too.
        pressed && key.kind == KeyKind.CHAR -> colors.accentSoft
        pressed -> colors.keyPressed
        else -> colors.key
    }
    val shadow = colors.shadow
    Box(
        Modifier
            .weight(key.width)
            .fillMaxSize()
            .onGloballyPositioned { cellLeft = it.boundsInRoot().left }
            // Keyed on the key alone: shift read when the finger lifts, so a fast second letter
            // is not lost when the first one turns shift off.
            .pointerInput(key) { keyGestures(key, state, actions, { bounds }, { cellLeft }) { pressed = it } }
            .padding(horizontal = 2.5.dp, vertical = 4.dp)
            .onGloballyPositioned { bounds = it.boundsInRoot() }
            // One thin shadow under each letter key: it reads as a key without a border.
            .drawBehind {
                if (!function && key.kind != KeyKind.ENTER) {
                    val radius = 8.dp.toPx()
                    drawRoundRect(shadow, topLeft = Offset(0f, 1.dp.toPx()), size = size, cornerRadius = CornerRadius(radius, radius))
                }
            }
            .clip(shape)
            .background(background),
        contentAlignment = Alignment.Center,
    ) {
        KeyFace(key, state.shiftState != Shift.State.OFF, state, colors)
    }
}

@Composable
private fun KeyFace(key: Key, upper: Boolean, state: KeyboardState, colors: KeyColors) {
    val ink = colors.ink
    when (key.kind) {
        KeyKind.CHAR -> Box(Modifier.fillMaxSize()) {
            Text(
                key.label(upper),
                style = Yozma.Body.copy(fontSize = if (key.text.length > 1) 15.sp else 22.sp, color = ink, lineHeight = 26.sp),
                modifier = Modifier.align(Alignment.Center),
            )
            Hint(key.hint, colors)
        }
        KeyKind.SPACE -> SpaceFace(key.text, state, colors)
        KeyKind.SHIFT -> KeyIcon(
            if (state.shiftState == Shift.State.LOCKED) KeyIcons.CapsLock else KeyIcons.Shift,
            t("kb.shift"),
            if (state.shiftState == Shift.State.OFF) ink else colors.accent,
        )
        KeyKind.BACKSPACE -> KeyIcon(KeyIcons.Backspace, t("kb.delete"), ink)
        KeyKind.GLOBE -> KeyIcon(KeyIcons.Globe, t("kb.switch"), ink)
        KeyKind.CLIPBOARD -> KeyIcon(KeyIcons.Clipboard, t("kb.clipboard"), ink)
        KeyKind.ENTER -> KeyIcon(enterIcon(state.enter), t("kb.enter"), colors.onAccent)
        // The comma with the emoji sign over it, both in the key's own ink, as on Gboard.
        KeyKind.COMMA_EMOJI -> {
            // Side by side where the row is low: one over the other, the comma fell off the key.
            val sign = @Composable { Icon(KeyIcons.Smile, contentDescription = t("kb.emoji"), tint = colors.muted, modifier = Modifier.size(13.dp)) }
            if (keyHeights() == Sideways) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(",", style = Yozma.Body.copy(fontSize = 20.sp, color = ink))
                    sign()
                }
            } else {
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    sign()
                    Text(",", style = Yozma.Body.copy(fontSize = 20.sp, lineHeight = 18.sp, color = ink))
                }
            }
        }
        KeyKind.SYMBOLS, KeyKind.MORE_SYMBOLS, KeyKind.LETTERS ->
            Text(key.text, style = Yozma.Label.copy(fontSize = 14.sp, color = ink), maxLines = 1)
    }
}

/**
 * The space bar: a small microphone, since holding it listens, and the language. Until the person has
 * held it a few times it says so in words. In a password box it is only a space bar.
 */
@Composable
private fun SpaceFace(language: String, state: KeyboardState, colors: KeyColors) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        if (!state.secret) {
            Icon(KeyIcons.Mic, contentDescription = null, tint = colors.muted, modifier = Modifier.size(15.dp))
            Spacer(Modifier.width(5.dp))
        }
        Text(
            if (state.teachHold && !state.languageChanged && !state.secret) t("kb.holdSpace") else language,
            style = Yozma.Small.copy(color = colors.muted, fontSize = 13.sp),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** The small sign in a key's top right corner: the digit or the emoji a long press gives. */
@Composable
private fun androidx.compose.foundation.layout.BoxScope.Hint(hint: String?, colors: KeyColors) {
    if (hint == null) return
    Text(
        hint,
        style = Yozma.Small.copy(fontSize = 10.sp, lineHeight = 11.sp, color = colors.muted),
        modifier = Modifier.align(Alignment.TopEnd).padding(top = 2.dp, end = 4.dp),
    )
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
 * One touch on a key. A letter goes in when the finger lifts, and while it is down its bubble shows
 * above it; held, it offers its other letters above it, and sliding picks one. Backspace repeats
 * while held. The space bar's touch goes to the service as it happens, since a hold there means
 * listening. Nothing new starts while the voice panel is up: that touch belongs to the panel.
 */
private suspend fun androidx.compose.ui.input.pointer.PointerInputScope.keyGestures(
    key: Key,
    state: KeyboardState,
    actions: KeyboardActions,
    bounds: () -> Rect,
    cellLeft: () -> Float,
    onPressed: (Boolean) -> Unit,
) {
    awaitEachGesture {
        val down = awaitFirstDown()
        if (state.voice != Voice.Idle) {
            waitForUpOrCancellation()
            return@awaitEachGesture
        }
        onPressed(true)
        actions.tick()
        // The bubble this touch put up. With two fingers the next letter's may already be there instead.
        var bubble: Preview? = null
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
                    // Held, it repeats; swiped left, it marks whole words and takes them on letting go.
                    actions.backspace()
                    val slop = 20.dp.toPx()
                    val step = 36.dp.toPx()
                    var words = 0
                    var repeating = true
                    var lifted = false
                    // The repeat keeps its own clock: a still finger still sends small moves, and
                    // waiting afresh after each of them would never let the repeat start.
                    var nextRepeat = SystemClock.uptimeMillis() + REPEAT_START_MS
                    while (true) {
                        val left = if (repeating) (nextRepeat - SystemClock.uptimeMillis()).coerceAtLeast(0L) else Long.MAX_VALUE
                        val event = withTimeoutOrNull(left) { awaitPointerEvent() }
                        if (event == null) {
                            actions.backspace()
                            nextRepeat = SystemClock.uptimeMillis() + REPEAT_EVERY_MS
                            continue
                        }
                        val change = event.changes.firstOrNull { it.id == down.id } ?: break
                        if (!change.pressed) {
                            lifted = true
                            break
                        }
                        val dx = change.position.x - down.position.x
                        val count = if (dx < -slop) 1 + ((-dx - slop) / step).toInt() else 0
                        if (count > 0) repeating = false
                        if (count != words) {
                            words = count
                            actions.selectWordsBack(count)
                            actions.tick()
                        }
                        change.consume()
                    }
                    if (!repeating) actions.endWordSwipe(delete = lifted && words > 0)
                }
                KeyKind.COMMA_EMOJI -> {
                    var up: PointerInputChange? = null
                    val quick = withTimeoutOrNull(LONG_PRESS_MS) { up = waitForUpOrCancellation(); true } != null
                    if (!quick) {
                        actions.press(KeyKind.COMMA_EMOJI)
                        waitForUpOrCancellation()
                    } else if (up != null) {
                        actions.type(",")
                    }
                }
                KeyKind.CHAR -> {
                    val upper = state.shiftState != Shift.State.OFF
                    val options = key.alternatives(upper)
                    bubble = Preview(bounds(), key.label(upper), more = options.isNotEmpty()).also { state.preview = it }
                    var up: PointerInputChange? = null
                    val quick = withTimeoutOrNull(LONG_PRESS_MS) { up = waitForUpOrCancellation(); true } != null
                    when {
                        quick -> if (up != null) actions.type(key.label(state.shiftState != Shift.State.OFF))
                        options.isEmpty() -> if (waitForUpOrCancellation() != null) actions.type(key.label(state.shiftState != Shift.State.OFF))
                        else -> {
                            if (state.preview == bubble) state.preview = null
                            val cell = maxOf(bounds().width, CHOICE_WIDTH.toPx())
                            val row = ChoiceRow.over(bounds().center.x, options, cell, state.width)
                            var picked = row.first
                            state.choices = Choices(bounds(), row, picked)
                            actions.tick()
                            while (true) {
                                val event = awaitPointerEvent()
                                val change = event.changes.firstOrNull { it.id == down.id } ?: break
                                if (!change.pressed) {
                                    actions.type(row.options[picked])
                                    break
                                }
                                change.consume()
                                val next = row.at(cellLeft() + change.position.x)
                                if (next != picked) {
                                    picked = next
                                    state.choices = Choices(bounds(), row, picked)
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
            if (key.kind == KeyKind.CHAR) {
                state.choices = null
                bubble?.let { if (state.preview == it) state.preview = it.copy(released = true) }
            }
        }
    }
}

/** The bubble over a pressed letter: wider than the key, standing on top of it, lifted by its shadow. */
@Composable
private fun KeyPreview(preview: Preview, width: Float, colors: KeyColors) {
    val density = LocalDensity.current
    val key = preview.key
    val bubbleWidth = maxOf(key.width * 1.5f, with(density) { 52.dp.toPx() })
    val bubbleHeight = maxOf(key.height * 1.15f, with(density) { 52.dp.toPx() })
    val left = (key.center.x - bubbleWidth / 2).let { if (width > 0f) it.coerceIn(0f, (width - bubbleWidth).coerceAtLeast(0f)) else it }
    val top = (key.top - bubbleHeight - with(density) { 2.dp.toPx() }).coerceAtLeast(0f)
    Box(
        Modifier
            .offset { IntOffset(left.roundToInt(), top.roundToInt()) }
            .size(with(density) { bubbleWidth.toDp() }, with(density) { bubbleHeight.toDp() })
            .shadow(8.dp, BubbleShape)
            .background(colors.key),
        contentAlignment = Alignment.Center,
    ) {
        Text(preview.text, style = Yozma.Body.copy(fontSize = 32.sp, lineHeight = 36.sp, color = colors.ink))
        // As on Gboard: more letters behind a hold.
        if (preview.more) {
            Text(
                "…",
                style = Yozma.Small.copy(fontSize = 12.sp, lineHeight = 12.sp, color = colors.muted),
                modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 2.dp),
            )
        }
    }
}

@Composable
private fun ChoicesPopup(choices: Choices, colors: KeyColors) {
    val density = LocalDensity.current
    val key = choices.key
    val cell = with(density) { choices.row.cell.toDp() }
    val top = (key.top - with(density) { (CHOICE_WIDTH + 14.dp).toPx() }).coerceAtLeast(0f)
    Row(
        Modifier
            .offset { IntOffset(choices.row.left.roundToInt(), top.roundToInt()) }
            .shadow(8.dp, BubbleShape)
            .background(colors.key)
            .padding(vertical = 4.dp),
    ) {
        choices.row.options.forEachIndexed { index, option ->
            val selected = index == choices.selected
            Box(Modifier.size(cell, CHOICE_WIDTH), contentAlignment = Alignment.Center) {
                Box(Modifier.size(CHOICE_WIDTH - 4.dp).clip(CircleShape).background(if (selected) colors.accent else Color.Transparent))
                Text(option, style = Yozma.Body.copy(fontSize = 24.sp, lineHeight = 28.sp, color = if (selected) colors.onAccent else colors.ink))
            }
        }
    }
}

/**
 * Over the whole keyboard while Yozma listens or writes. Tapped on: cancel at the left, done at the
 * right. Space held: no buttons, letting go is done. Writing: dots, nothing to press.
 */
@Composable
private fun VoicePanel(voice: Voice, state: KeyboardState, actions: KeyboardActions, colors: KeyColors) {
    Box(
        Modifier
            .fillMaxSize()
            .background(colors.backdrop)
            // Swallows touches, so a tap on the panel never types the key under it.
            .pointerInput(Unit) { awaitEachGesture { awaitFirstDown().consume(); waitForUpOrCancellation() } },
    ) {
        if (voice is Voice.Listening && voice.handsFree) {
            RoundAction(Icons.Filled.Close, t("kb.cancel"), colors.function, colors.ink, actions::cancelVoice, Modifier.align(Alignment.TopStart))
            RoundAction(Icons.Filled.Check, t("kb.done"), colors.accent, colors.onAccent, actions::finishVoice, Modifier.align(Alignment.TopEnd))
        }
        Column(Modifier.align(Alignment.Center), horizontalAlignment = Alignment.CenterHorizontally) {
            if (voice is Voice.Processing) {
                Dots(colors.accent)
            } else {
                VoiceBars(state.level, colors.accent, Modifier.width(220.dp).height(64.dp))
            }
            Spacer(Modifier.height(14.dp))
            val label = when (voice) {
                is Voice.Listening -> if (voice.handsFree) t("kb.listening") else t("kb.release")
                else -> t("kb.processing")
            }
            Text(label, style = Yozma.Label.copy(color = colors.muted, fontSize = 15.sp, fontWeight = FontWeight.Medium))
            (voice as? Voice.Listening)?.warning?.let {
                Spacer(Modifier.height(6.dp))
                Text(it, style = Yozma.Small.copy(color = colors.warning), maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

@Composable
private fun RoundAction(icon: ImageVector, description: String, background: Color, tint: Color, onClick: () -> Unit, modifier: Modifier) {
    Box(
        modifier
            .padding(10.dp)
            .size(46.dp)
            .clip(CircleShape)
            .background(background)
            .clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = description, tint = tint, modifier = Modifier.size(24.dp))
    }
}

/**
 * Bars that follow the voice as a person sees it. The loudness rises quickly and falls slowly, the
 * middle bars reach highest, and each bar wanders a little on its own, so speech looks like speech;
 * in silence the bars rest as still dots instead of swinging on a timer.
 */
@Composable
private fun VoiceBars(level: Float, color: Color, modifier: Modifier) {
    val latest by rememberUpdatedState(level)
    val count = 23
    val shown = remember { FloatArray(count) }
    val wander = remember { FloatArray(count) { 0.8f } }
    val goal = remember { FloatArray(count) { 0.8f } }
    var frame by remember { mutableLongStateOf(0L) }
    LaunchedEffect(Unit) {
        val random = Random(System.nanoTime())
        var loud = 0f
        var last = 0L
        var nextWander = 0L
        while (true) {
            withFrameNanos { now ->
                val dt = if (last == 0L) 0.016f else ((now - last) / 1e9f).coerceIn(0f, 0.1f)
                last = now
                // A quiet room reads about 0.1 here; below that is silence.
                val heard = ((latest.coerceIn(0f, 1f) - 0.12f) / 0.88f).coerceAtLeast(0f)
                loud += (heard - loud) * (1f - exp(-dt / if (heard > loud) 0.05f else 0.2f))
                if (now >= nextWander) {
                    for (i in 0 until count) goal[i] = 0.55f + 0.45f * random.nextFloat()
                    nextWander = now + 120_000_000L
                }
                val middle = (count - 1) / 2f
                for (i in 0 until count) {
                    wander[i] += (goal[i] - wander[i]) * (1f - exp(-dt / 0.12f))
                    val x = (i - middle) / middle
                    val envelope = 0.2f + 0.8f * exp(-x * x * 2.4f)
                    val want = (loud * envelope * wander[i]).coerceIn(0f, 1f)
                    shown[i] += (want - shown[i]) * (1f - exp(-dt / 0.06f))
                }
                frame = now
            }
        }
    }
    Canvas(modifier) {
        // Read here, so every frame redraws only this canvas.
        if (frame < 0L) return@Canvas
        val gap = size.width / count
        val bar = gap * 0.5f
        for (i in 0 until count) {
            val height = (bar + (size.height - bar) * shown[i]).coerceIn(bar, size.height)
            drawRoundRect(
                color = color,
                topLeft = Offset(i * gap + (gap - bar) / 2, (size.height - height) / 2),
                size = Size(bar, height),
                cornerRadius = CornerRadius(bar / 2, bar / 2),
            )
        }
    }
}

/** Three dots that rise in turn while the words are being written. */
@Composable
private fun Dots(color: Color) {
    val phase by rememberInfiniteTransition(label = "dots").animateFloat(
        initialValue = 0f,
        targetValue = 1f,
        animationSpec = infiniteRepeatable(tween(1_100, easing = LinearEasing), RepeatMode.Restart),
        label = "pulse",
    )
    Row(Modifier.height(64.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp)) {
        for (i in 0 until 3) {
            val wave = ((sin((phase - i / 6f) * 2 * PI) + 1) / 2).toFloat()
            Box(
                Modifier
                    .offset { IntOffset(0, (-6 * wave * density).roundToInt()) }
                    .size(10.dp)
                    .alpha(0.45f + 0.55f * wave)
                    .clip(CircleShape)
                    .background(color),
            )
        }
    }
}
