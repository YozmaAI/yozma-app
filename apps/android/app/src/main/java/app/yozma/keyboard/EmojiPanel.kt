package app.yozma.keyboard

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.yozma.ui.Yozma
import app.yozma.ui.t

/** The emoji people reach for most, by kind, as the tabs show them. */
private val EMOJI: List<Pair<String, List<String>>> = listOf(
    "😀" to "😀 😃 😄 😁 😆 😅 😂 🤣 🙂 🙃 😉 😊 😇 🥰 😍 🤩 😘 😗 😚 😋 😛 😜 🤪 😝 🤑 🤗 🤭 🤫 🤔 🤐 🤨 😐 😑 😶 😏 😒 🙄 😬 😌 😔 😪 😴 😷 🤒 🤕 🤢 🥵 🥶 😵 🤯 🥳 😎 🤓 🧐 😕 😟 🙁 😮 😯 😲 😳 🥺 😦 😧 😨 😰 😥 😢 😭 😱 😖 😣 😞 😓 😩 😫 🥱 😤 😡 😠 🤬 😈 💀 💩 🤡 👻 👽 🤖".split(' '),
    "👍" to "👍 👎 👌 🤌 ✌️ 🤞 🤟 🤘 🤙 👈 👉 👆 👇 ☝️ ✋ 🤚 🖐️ 🖖 👋 👏 🙌 👐 🤲 🤝 🙏 ✍️ 💪 🦾 👀 👁️ 👄 🧠 👶 🧒 👦 👧 🧑 👨 👩 🧔 👴 👵 🙋 🙇 🤦 🤷 💁 🙆 🙅 🧑‍💻 👨‍🎓 👩‍🎓 👨‍🏫 👩‍🏫 👪".split(' '),
    "❤️" to "❤️ 🧡 💛 💚 💙 💜 🖤 🤍 🤎 💔 ❣️ 💕 💞 💓 💗 💖 💘 💝 💟 ✨ 🔥 💯 ⭐ 🌟 💫 💥 💢 💤 💬 🎉 🎊 🎁 🎈 🏆 🥇 ✅ ❌ ⚠️ ❗ ❓ 🆗 🆕 🔴 🟢 🔵 ⚪ ⚫".split(' '),
    "🌸" to "🐶 🐱 🐭 🐹 🐰 🦊 🐻 🐼 🐨 🐯 🦁 🐮 🐷 🐸 🐵 🐔 🐧 🐦 🦅 🦉 🐴 🦄 🐝 🦋 🐌 🐞 🐢 🐍 🐟 🐬 🐳 🌸 🌹 🌺 🌻 🌷 🌱 🌿 🍀 🍁 🍂 🌳 🌵 🌙 ☀️ ⛅ 🌧️ ❄️ 🌈 🌊".split(' '),
    "🍎" to "🍎 🍐 🍊 🍋 🍌 🍉 🍇 🍓 🍒 🍑 🥭 🍍 🥥 🥝 🍅 🥕 🌽 🥔 🧅 🧄 🥒 🍞 🥐 🧀 🥚 🍳 🥩 🍗 🍖 🌭 🍔 🍟 🍕 🥪 🌯 🥗 🍝 🍜 🍲 🍚 🍰 🎂 🍩 🍪 🍫 🍬 🍦 ☕ 🍵 🥛 🧃 🥤".split(' '),
    "⚽" to "⚽ 🏀 🏈 ⚾ 🎾 🏐 🏓 🥊 🏋️ 🚴 🏊 🎮 🎲 🎯 🎵 🎶 🎤 🎧 🎸 🎹 📱 💻 ⌨️ 🖥️ 📷 📞 ⏰ 📚 📖 ✏️ 📝 📌 📎 🔑 🔒 💡 💰 💳 🛒 🚗 🚕 🚌 ✈️ 🚀 🏠 🏫 🏢 🕌 🗺️".split(' '),
)

/**
 * The emoji page: the last ones used, then each kind, eight to a row. A tap types one; the bottom
 * row goes back to the letters or rubs out.
 */
@Composable
fun EmojiPanel(state: KeyboardState, actions: KeyboardActions, colors: KeyColors, modifier: Modifier) {
    val tabs = listOf("🕘" to state.recentEmoji) + EMOJI
    var tab by remember { mutableIntStateOf(if (state.recentEmoji.isEmpty()) 1 else 0) }
    val grid = rememberLazyGridState()
    LaunchedEffect(tab) { grid.scrollToItem(0) }
    Column(modifier) {
        Row(Modifier.fillMaxWidth().height(36.dp), verticalAlignment = Alignment.CenterVertically) {
            tabs.forEachIndexed { index, (icon, _) ->
                Box(
                    Modifier
                        .weight(1f)
                        .fillMaxHeight()
                        .padding(horizontal = 2.dp, vertical = 3.dp)
                        .clip(RoundedCornerShape(8.dp))
                        .background(if (index == tab) colors.function else colors.backdrop)
                        .clickable { tab = index },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(icon, style = Yozma.Body.copy(fontSize = 17.sp))
                }
            }
        }
        LazyVerticalGrid(GridCells.Fixed(8), state = grid, modifier = Modifier.weight(1f).fillMaxWidth()) {
            items(tabs[tab].second) { emoji ->
                Box(
                    Modifier
                        .height(40.dp)
                        .clip(RoundedCornerShape(8.dp))
                        .clickable { actions.typeEmoji(emoji) },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(emoji, style = Yozma.Body.copy(fontSize = 24.sp, lineHeight = 28.sp))
                }
            }
        }
        Row(Modifier.fillMaxWidth().height(48.dp).padding(top = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            PanelKey(Modifier.width(72.dp), colors, onClick = { actions.press(KeyKind.LETTERS) }) {
                Text(state.language.lettersLabel, style = Yozma.Label.copy(fontSize = 14.sp, color = colors.ink))
            }
            PanelKey(Modifier.weight(1f), colors, background = colors.key, onClick = { actions.type(" ") }) {}
            BackspaceKey(Modifier.width(72.dp), colors, actions)
        }
    }
}

/** Rubs out one sign with a tap, and goes on while it is held, as the one among the letters does. */
@Composable
private fun BackspaceKey(modifier: Modifier, colors: KeyColors, actions: KeyboardActions) {
    Box(
        modifier
            .fillMaxHeight()
            .padding(horizontal = 3.dp, vertical = 2.dp)
            .clip(RoundedCornerShape(6.dp))
            .background(colors.function)
            .semantics { onClick { actions.backspace(); true } }
            .pointerInput(actions) {
                awaitEachGesture {
                    awaitFirstDown()
                    actions.tick()
                    actions.backspace()
                    var wait = REPEAT_START_MS
                    while (withTimeoutOrNull(wait) { waitForUpOrCancellation(); true } == null) {
                        actions.backspace()
                        wait = REPEAT_EVERY_MS
                    }
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        Icon(KeyIcons.Backspace, contentDescription = t("kb.delete"), tint = colors.ink, modifier = Modifier.size(22.dp))
    }
}

@Composable
private fun PanelKey(
    modifier: Modifier,
    colors: KeyColors,
    background: androidx.compose.ui.graphics.Color = colors.function,
    onClick: () -> Unit,
    content: @Composable () -> Unit,
) {
    Box(
        modifier
            .fillMaxHeight()
            .padding(horizontal = 3.dp, vertical = 2.dp)
            .clip(RoundedCornerShape(6.dp))
            .background(background)
            .clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        content()
    }
}

/**
 * What was copied while the keyboard was about, the newest first, as on Gboard. A tap pastes it.
 * Kept only while the keyboard runs, never saved, and never a copy an app marked as secret.
 */
@Composable
fun ClipboardPanel(state: KeyboardState, actions: KeyboardActions, colors: KeyColors, modifier: Modifier) {
    Column(modifier) {
        if (state.clips.isEmpty()) {
            Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                Text(t("kb.clipEmpty"), style = Yozma.Small.copy(color = colors.muted, fontSize = 14.sp))
            }
        } else {
            LazyColumn(Modifier.weight(1f).fillMaxWidth()) {
                items(state.clips.size) { index ->
                    val clip = state.clips[index]
                    Box(
                        Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 4.dp, vertical = 3.dp)
                            .clip(RoundedCornerShape(10.dp))
                            .background(colors.key)
                            .clickable { actions.paste(clip) }
                            .padding(horizontal = 14.dp, vertical = 10.dp),
                    ) {
                        Text(clip, style = Yozma.Body.copy(fontSize = 15.sp, lineHeight = 20.sp, color = colors.ink), maxLines = 3, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
        }
        Row(Modifier.fillMaxWidth().height(48.dp).padding(top = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            PanelKey(Modifier.width(72.dp), colors, onClick = { actions.press(KeyKind.LETTERS) }) {
                Text(state.language.lettersLabel, style = Yozma.Label.copy(fontSize = 14.sp, color = colors.ink))
            }
            PanelKey(Modifier.weight(1f), colors, background = colors.key, onClick = { actions.type(" ") }) {}
            BackspaceKey(Modifier.width(72.dp), colors, actions)
        }
    }
}
