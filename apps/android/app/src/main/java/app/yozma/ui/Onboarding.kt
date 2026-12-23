package app.yozma.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Check
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.ui.layout.ContentScale
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.sp
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.res.ResourcesCompat
import androidx.core.widget.doAfterTextChanged
import android.view.Gravity
import android.widget.EditText
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import app.yozma.R

/**
 * The order setup goes in. Each step that waits on Android moves on by itself once it is granted.
 * Yozma's keyboard is the way in, and needs only the microphone. The steps after TRY are the
 * floating button's (drawing over apps, the accessibility service, the battery), asked only of one
 * who chooses the button instead, from the keyboard step or from Settings. VOICE asks once about
 * donating voices, only to a signed-in person while the server collects them; "Not now" is the default.
 */
enum class Step {
    WELCOME, SIGN_IN, LANGUAGES, VOICE, MICROPHONE, KEYBOARD, TRY, OVERLAY, DISCLOSURE, GUIDE, BATTERY;

    /** One of the floating button's own steps, which the progress bar does not count. */
    val advanced: Boolean get() = ordinal > TRY.ordinal
}

/** Everything the screens can ask the activity to do. */
interface Actions : LibraryActions {
    fun signIn(provider: String)
    fun requestMicrophone()
    fun requestNotifications()
    fun openOverlaySettings()
    fun openAccessibilitySettings()
    /** Android's list of keyboards, to switch Yozma's on. */
    fun openKeyboardSettings()
    /** Android's keyboard picker, to make Yozma's the one in use. */
    fun pickKeyboard()
    fun openAppDetails()
    fun openAutostart()
    fun openBatterySettings()
    fun openUrl(url: String)
    fun saveLanguages(languages: List<String>, cyrillic: Boolean, apostrophe: String)
    /** One style for every app: punctuation and capitals only, Plus and Pro only. */
    fun setStyle(style: String)
    fun setLiveText(on: Boolean)
    fun setCloudModel(on: Boolean)
    /** The person's own style in their words, which a model applies; Plus and Pro only. */
    fun setOwnStyle(text: String)
    fun startBubble()
    /** The floating button, asking first for whatever it still lacks. */
    fun turnOnButton()
    fun stopBubble()
    fun finishSetup()
    fun goTo(step: Step)
    fun signOut()
    fun openDiagnostics()
    /** Asks the backend first; a no deletes every voice given so far. */
    fun setVoiceDonation(granted: Boolean)
    fun openInvite()
    /** Android's share sheet with the invite link. */
    fun shareInvite(link: String)
    fun enterInviteCode(code: String, done: (CodeOutcome) -> Unit)
    /** Android's file picker, for audio. What is picked goes to text at once. */
    fun pickAudioFile()
    /** Stops the file on its way; what came back so far stays. */
    fun cancelFile()
    /** Android's share sheet with a text, to send it on or keep it in another app. */
    fun shareText(text: String)
    fun loadHistorySync()
    fun turnOnHistorySync()
    fun turnOffHistorySync()
    /** `code` is the six digits the person read on the waiting device. */
    fun approveHistoryDevice(deviceId: String, code: String)
    fun recoverHistory(code: String)
    fun newRecoveryCode()
    fun startHistoryOver()
}

@Composable
fun Onboarding(state: AppState, actions: Actions) {
    // Each step slides in from the side the person is heading to, and the old one fades away, so
    // a new screen never simply replaces the last one.
    AnimatedContent(
        targetState = state.step,
        transitionSpec = {
            val forward = targetState.ordinal >= initialState.ordinal
            val enter = slideInHorizontally(tween(STEP_MS)) { width -> if (forward) width / 3 else -width / 3 } + fadeIn(tween(STEP_MS))
            val exit = slideOutHorizontally(tween(STEP_MS)) { width -> if (forward) -width / 3 else width / 3 } + fadeOut(tween(STEP_MS / 2))
            enter togetherWith exit
        },
        label = "step",
    ) { step ->
        // How far along setup is, drawn by Page: the welcome screen itself does not count.
        val share = if (step == Step.WELCOME || step.advanced) null else step.ordinal.toFloat() / Step.TRY.ordinal
        CompositionLocalProvider(LocalProgress provides share) { Steps(step, state, actions) }
    }
}

private const val STEP_MS = 320

@Composable
private fun Steps(step: Step, state: AppState, actions: Actions) {
    when (step) {
        Step.WELCOME -> Welcome(actions)
        Step.SIGN_IN -> SignIn(state, actions)
        Step.LANGUAGES -> Languages(state, actions)
        Step.VOICE -> VoiceStep(actions)
        Step.MICROPHONE -> Ask(
            title = t("mic.title"),
            body = t("mic.body"),
            action = t("mic.action"),
            onAction = actions::requestMicrophone,
            art = R.drawable.art_listen,
        )
        Step.KEYBOARD -> KeyboardStep(actions)
        Step.OVERLAY -> Ask(
            title = t("overlay.title"),
            body = t("overlay.body"),
            action = t("common.toSettings"),
            onAction = actions::openOverlaySettings,
            picture = { DemoChat() },
        )
        Step.DISCLOSURE -> Disclosure(actions)
        Step.GUIDE -> Guide(actions)
        Step.BATTERY -> Battery(actions)
        Step.TRY -> Try(actions)
    }
}

/** Setup progress for the page being drawn, 0..1, or null for none. */
private val LocalProgress = compositionLocalOf<Float?> { null }

@Composable
fun Page(art: Int? = null, content: @Composable () -> Unit, bottom: @Composable () -> Unit) {
    val share = LocalProgress.current
    Backdrop(ribbons = true) {
        Column(
            Modifier
                .fillMaxSize()
                .systemBarsPadding()
                .imePadding()
                .padding(horizontal = 24.dp, vertical = 16.dp),
        ) {
            if (share != null) {
                Spacer(Modifier.height(4.dp))
                Meter(share, track = Yozma.Line, fill = Yozma.Green)
            }
            Column(
                Modifier
                    .weight(1f)
                    .verticalScroll(rememberScrollState()),
            ) {
                art?.let { Painting(it) }
                content()
            }
            Spacer(Modifier.height(16.dp))
            bottom()
        }
    }
}

/** One of the paintings across the top of a step, with the site's 24 dp room corners. */
@Composable
private fun Painting(art: Int) {
    Spacer(Modifier.height(12.dp))
    Image(
        painterResource(art),
        contentDescription = null,
        contentScale = ContentScale.Crop,
        modifier = Modifier
            .fillMaxWidth()
            .height(190.dp)
            .clip(RoundedCornerShape(24.dp)),
    )
}

@Composable
private fun Welcome(actions: Actions) {
    Page(
        art = R.drawable.art_welcome,
        content = {
            Spacer(Modifier.height(20.dp))
            Row(verticalAlignment = Alignment.CenterVertically) {
                Image(
                    painterResource(R.mipmap.ic_launcher),
                    contentDescription = null,
                    modifier = Modifier.size(32.dp).clip(RoundedCornerShape(9.dp)),
                )
                Spacer(Modifier.width(10.dp))
                Text("Yozma", style = Yozma.Subheading)
            }
            Spacer(Modifier.height(16.dp))
            Text(
                buildAnnotatedString {
                    append(t("welcome.title1"))
                    withStyle(SpanStyle(fontFamily = Yozma.Serif, fontStyle = FontStyle.Italic, fontWeight = FontWeight.Medium, color = Yozma.Green)) { append(t("welcome.title2")) }
                    append(t("welcome.title3"))
                },
                style = Yozma.Title.copy(fontSize = 36.sp, lineHeight = 42.sp),
            )
            Spacer(Modifier.height(10.dp))
            Text(t("welcome.body"), style = Yozma.Body.copy(color = Yozma.Muted))
        },
        bottom = {
            LanguagePicker()
            Spacer(Modifier.height(16.dp))
            PrimaryButton(t("common.continue")) { actions.goTo(Step.SIGN_IN) }
        },
    )
}

/** A message being written in some chat, with the button listening beside it: what Yozma does, shown. */
@Composable
private fun DemoChat() {
    CardBox(padding = 16.dp) {
        // Their message on the left, as chats draw it; the reply is being spoken below.
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.Start) {
            Text(
                t("welcome.demoThem"),
                style = Yozma.Body.copy(fontSize = 15.sp, lineHeight = 21.sp),
                modifier = Modifier
                    .clip(RoundedCornerShape(16.dp, 16.dp, 16.dp, 4.dp))
                    .background(Yozma.GreenSoft)
                    .padding(horizontal = 14.dp, vertical = 10.dp),
            )
        }
        Spacer(Modifier.height(14.dp))
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                t("welcome.demoYou"),
                style = Yozma.Body.copy(fontSize = 15.sp, lineHeight = 21.sp),
                modifier = Modifier
                    .weight(1f)
                    .clip(RoundedCornerShape(16.dp))
                    .border(1.dp, Yozma.Line, RoundedCornerShape(16.dp))
                    .background(Yozma.Backdrop)
                    .padding(horizontal = 14.dp, vertical = 10.dp),
            )
            Spacer(Modifier.width(10.dp))
            // The button itself, as it looks while listening.
            Row(
                Modifier
                    .clip(RoundedCornerShape(16.dp))
                    .background(Yozma.BarGreen)
                    .padding(horizontal = 12.dp, vertical = 14.dp),
                horizontalArrangement = Arrangement.spacedBy(3.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                listOf(8, 14, 20, 12, 18, 10).forEach { height ->
                    Box(
                        Modifier
                            .size(width = 3.dp, height = height.dp)
                            .clip(RoundedCornerShape(2.dp))
                            .background(Yozma.Cream),
                    )
                }
            }
        }
    }
}

@Composable
private fun SignIn(state: AppState, actions: Actions) {
    Page(
        art = R.drawable.art_banner_dictionary,
        content = {
            Spacer(Modifier.height(24.dp))
            Text(t("signin.title"), style = Yozma.Title)
            Spacer(Modifier.height(12.dp))
            Text(t("signin.body"), style = Yozma.Body)
            state.loginMessage?.let {
                Spacer(Modifier.height(16.dp))
                Text(it, style = Yozma.Body.copy(color = Yozma.Green))
            }
        },
        bottom = {
            PrimaryButton(t("signin.google")) { actions.signIn("google") }
            Spacer(Modifier.height(12.dp))
            SecondaryButton(t("signin.telegram")) { actions.signIn("telegram") }
            Spacer(Modifier.height(16.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                Text(t("link.terms"), style = Yozma.Small, modifier = Modifier.clickable { actions.openUrl(TERMS) })
                Text(t("link.privacy"), style = Yozma.Small, modifier = Modifier.clickable { actions.openUrl(PRIVACY) })
            }
            Spacer(Modifier.height(4.dp))
            Text(t("signin.agree"), style = Yozma.Small)
        },
    )
}

/**
 * Which languages the person speaks: Uzbek, Russian or both. Each has its own model on the phone
 * and only the one the dictation language names listens, Uzbek first when both are ticked, as on
 * the desktop. Both models come inside the app, so each says the room it takes rather than a
 * download; a phone whose build hears only in the cloud (32-bit) is not told about them.
 */
@Composable
private fun Languages(state: AppState, actions: Actions) {
    // The apostrophe is left at the 2026 alphabet: it is in Settings for whoever wants it otherwise.
    var uzbek by remember { mutableStateOf(I18n.lang != Lang.RU) }
    var russian by remember { mutableStateOf(I18n.lang == Lang.RU) }
    var cyrillic by remember { mutableStateOf(false) }
    val onPhone = state.library.settings?.onDevice == true
    val languages = speechLanguagesFor(uzbek, russian)
    Page(
        art = R.drawable.art_banner_notes,
        content = {
            Spacer(Modifier.height(24.dp))
            Text(t("speech.titleMany"), style = Yozma.Title)
            Spacer(Modifier.height(16.dp))
            LanguageCard(t("lang.uz"), if (onPhone) t("speech.onPhone", SPEECH_MODEL_MB) else null, uzbek) { uzbek = !uzbek }
            Spacer(Modifier.height(8.dp))
            LanguageCard(t("lang.ru"), if (onPhone) t("speech.onPhone", SPEECH_MODEL_MB) else null, russian) { russian = !russian }
            Spacer(Modifier.height(12.dp))
            Text(t("speech.mixed"), style = Yozma.Small)
            if (uzbek && russian) {
                Spacer(Modifier.height(6.dp))
                Text(t("speech.both"), style = Yozma.Small)
            }
            Spacer(Modifier.height(20.dp))
            Text(t("lang.script"), style = Yozma.Label)
            Spacer(Modifier.height(8.dp))
            Choice(listOf(t("lang.latin"), t("lang.cyrillic")), if (cyrillic) 1 else 0) { cyrillic = it == 1 }
        },
        bottom = {
            if (languages == null) {
                Text(t("speech.none"), style = Yozma.Small, modifier = Modifier.padding(bottom = 8.dp))
            } else {
                PrimaryButton(t("common.continue")) { actions.saveLanguages(languages, cyrillic, "new") }
            }
        },
    )
}

/** One language that can be ticked, with the room its model takes beneath its name. */
@Composable
private fun LanguageCard(name: String, size: String?, checked: Boolean, onClick: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(16.dp))
            .background(if (checked) Yozma.GreenSoft else Yozma.Paper)
            .border(1.dp, if (checked) Yozma.Green else Yozma.Line, RoundedCornerShape(16.dp))
            .clickable(onClick = onClick)
            .padding(horizontal = 16.dp, vertical = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            Modifier
                .size(22.dp)
                .clip(RoundedCornerShape(6.dp))
                .background(if (checked) Yozma.Green else Yozma.Paper)
                .border(1.dp, if (checked) Yozma.Green else Yozma.LineStrong, RoundedCornerShape(6.dp)),
            contentAlignment = Alignment.Center,
        ) {
            if (checked) Icon(Icons.Filled.Check, contentDescription = null, tint = Yozma.Cream, modifier = Modifier.size(16.dp))
        }
        Spacer(Modifier.width(12.dp))
        Column {
            Text(name, style = Yozma.Label)
            size?.let { Text(it, style = Yozma.Small) }
        }
    }
}

/** A closed field that opens a list: one choice among a few, with room for long names. */
@Composable
fun Dropdown(options: List<String>, chosen: Int, onChoose: (Int) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        Row(
            Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(16.dp))
                .background(Yozma.Paper)
                .border(1.dp, Yozma.LineStrong, RoundedCornerShape(16.dp))
                .clickable { open = true }
                .padding(horizontal = 18.dp, vertical = 15.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(options[chosen], style = Yozma.Label, modifier = Modifier.weight(1f))
            Icon(Icons.Filled.ArrowDropDown, contentDescription = null, tint = Yozma.Muted)
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }, modifier = Modifier.background(Yozma.Paper)) {
            options.forEachIndexed { index, label ->
                DropdownMenuItem(
                    text = { Text(label, style = Yozma.Body.copy(color = if (index == chosen) Yozma.Green else Yozma.Ink)) },
                    onClick = {
                        onChoose(index)
                        open = false
                    },
                )
            }
        }
    }
}

@Composable
fun Toggle(label: String, checked: Boolean, onChange: (Boolean) -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .clickable { onChange(!checked) }
            .padding(vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, style = Yozma.Body, modifier = Modifier.weight(1f))
        Switch(
            checked = checked,
            onCheckedChange = onChange,
            colors = SwitchDefaults.colors(
                checkedThumbColor = Yozma.Cream,
                checkedTrackColor = Yozma.Green,
                uncheckedThumbColor = Yozma.Muted,
                uncheckedTrackColor = Yozma.Paper,
                uncheckedBorderColor = Yozma.Line,
            ),
        )
    }
}

@Composable
private fun Choice(options: List<String>, chosen: Int, onChoose: (Int) -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(50))
            .background(Yozma.Paper)
            .border(1.dp, Yozma.Line, RoundedCornerShape(50))
            .padding(4.dp),
    ) {
        options.forEachIndexed { index, option ->
            val selected = index == chosen
            Box(
                Modifier
                    .weight(1f)
                    .clip(RoundedCornerShape(50))
                    .background(if (selected) Yozma.Green else Color.Transparent)
                    .clickable { onChoose(index) }
                    .padding(vertical = 12.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(option, style = Yozma.Label.copy(color = if (selected) Yozma.Cream else Yozma.Ink))
            }
        }
    }
}

@Composable
private fun Ask(title: String, body: String, action: String, onAction: () -> Unit, art: Int? = null, picture: (@Composable () -> Unit)? = null) {
    Page(
        art = art,
        content = {
            Spacer(Modifier.height(if (art == null && picture == null) 48.dp else 24.dp))
            picture?.let {
                it()
                Spacer(Modifier.height(24.dp))
            }
            Text(title, style = Yozma.Title)
            Spacer(Modifier.height(12.dp))
            Text(body, style = Yozma.Body.copy(color = Yozma.Muted))
        },
        bottom = { PrimaryButton(action, onClick = onAction) },
    )
}

/**
 * Yozma's keyboard, switched on and chosen: the way to dictate that needs no other permission.
 * Settings is in front for the first half, the picker for the second, so this looks again every
 * second and moves on once Yozma's keyboard is the one in use.
 */
@Composable
private fun KeyboardStep(actions: Actions) {
    val context = androidx.compose.ui.platform.LocalContext.current
    var enabled by remember { mutableStateOf(app.yozma.Permissions.keyboardEnabled(context)) }
    LaunchedEffect(Unit) {
        while (true) {
            enabled = app.yozma.Permissions.keyboardEnabled(context)
            if (app.yozma.Permissions.keyboardChosen(context)) {
                actions.goTo(Step.TRY)
                break
            }
            kotlinx.coroutines.delay(1_000)
        }
    }
    Page(
        content = {
            Spacer(Modifier.height(24.dp))
            KeyboardPicture()
            Spacer(Modifier.height(24.dp))
            Text(t("keyboard.title"), style = Yozma.Title)
            Spacer(Modifier.height(12.dp))
            Text(t("keyboard.body"), style = Yozma.Body.copy(color = Yozma.Muted))
            Spacer(Modifier.height(20.dp))
            GuideStep("1", t("keyboard.step1"))
            GuideStep("2", t("keyboard.step2"))
            CardBox(padding = 16.dp) {
                Text(t("keyboard.privacyTitle"), style = Yozma.Label)
                Spacer(Modifier.height(6.dp))
                Text(t("keyboard.privacy"), style = Yozma.Body)
            }
            Spacer(Modifier.height(16.dp))
            Text(
                t("keyboard.advanced"),
                style = Yozma.Label.copy(color = Yozma.Green),
                modifier = Modifier.clickable { actions.turnOnButton() },
            )
            Spacer(Modifier.height(6.dp))
            Text(t("keyboard.advancedHint"), style = Yozma.Small)
        },
        bottom = {
            if (enabled) {
                PrimaryButton(t("keyboard.choose")) { actions.pickKeyboard() }
            } else {
                PrimaryButton(t("keyboard.enable")) { actions.openKeyboardSettings() }
            }
            Spacer(Modifier.height(12.dp))
            SecondaryButton(t("common.notNow")) { actions.goTo(Step.TRY) }
        },
    )
}

/** A small drawing of the keyboard: Yozma's bar with the microphone at the top right, keys under it. */
@Composable
fun KeyboardPicture() {
    val shape = RoundedCornerShape(16.dp)
    Column(
        Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(Yozma.Backdrop)
            .border(1.dp, Yozma.Line, shape)
            .padding(10.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Row(Modifier.fillMaxWidth().padding(bottom = 2.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("Yozma", style = Yozma.Label.copy(color = Yozma.Green, fontSize = 14.sp), modifier = Modifier.weight(1f))
            Box(Modifier.size(34.dp).clip(RoundedCornerShape(50)).background(Yozma.Green), contentAlignment = Alignment.Center) {
                Icon(app.yozma.keyboard.KeyIcons.Mic, contentDescription = null, tint = Yozma.Cream, modifier = Modifier.size(18.dp))
            }
        }
        for (keys in listOf(10, 9, 7)) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(5.dp, Alignment.CenterHorizontally)) {
                repeat(keys) {
                    Box(Modifier.size(width = 22.dp, height = 28.dp).clip(RoundedCornerShape(6.dp)).background(Yozma.Paper).border(1.dp, Yozma.Line, RoundedCornerShape(6.dp)))
                }
            }
        }
        Box(
            Modifier.fillMaxWidth(0.6f).height(28.dp).align(Alignment.CenterHorizontally).clip(RoundedCornerShape(6.dp)).background(Yozma.Paper).border(1.dp, Yozma.Line, RoundedCornerShape(6.dp)),
            contentAlignment = Alignment.Center,
        ) {
            Text(t("keyboard.holdSpace"), style = Yozma.Small.copy(fontSize = 11.sp))
        }
    }
}

/** What Google Play calls a prominent disclosure: said in full before Settings is opened. */
@Composable
private fun Disclosure(actions: Actions) {
    Page(
        art = R.drawable.art_banner_snippets,
        content = {
            Spacer(Modifier.height(24.dp))
            Text(t("a11y.title"), style = Yozma.Title)
            Spacer(Modifier.height(16.dp))
            CardBox {
                Section(t("a11y.whyTitle"), t("a11y.why"))
                Spacer(Modifier.height(14.dp))
                Section(t("a11y.seesTitle"), t("a11y.sees"))
                Spacer(Modifier.height(14.dp))
                Section(t("a11y.whereTitle"), t("a11y.where"))
                Spacer(Modifier.height(14.dp))
                Section(t("a11y.privacyTitle"), t("a11y.privacy"))
                Spacer(Modifier.height(14.dp))
                Text(
                    t("link.privacy"),
                    style = Yozma.Label.copy(color = Yozma.Green),
                    modifier = Modifier.clickable { actions.openUrl(PRIVACY) },
                )
            }
        },
        bottom = {
            PrimaryButton(t("a11y.agree")) { actions.goTo(Step.GUIDE) }
            Spacer(Modifier.height(12.dp))
            SecondaryButton(t("common.notNow")) { actions.goTo(Step.BATTERY) }
        },
    )
}

/**
 * Asked once, during setup: the same words as the Settings dialog. Nothing is collected unless the
 * person presses "I agree"; "Not now" is the default and the switch stays in Settings.
 */
@Composable
private fun VoiceStep(actions: Actions) {
    Page(
        art = R.drawable.art_listen,
        content = {
            Spacer(Modifier.height(24.dp))
            Text(t("donate.title"), style = Yozma.Title)
            Spacer(Modifier.height(12.dp))
            Text(t("donate.setupLead"), style = Yozma.Body.copy(color = Yozma.Muted))
            Spacer(Modifier.height(16.dp))
            CardBox {
                Text(t("donate.what"), style = Yozma.Body)
                Spacer(Modifier.height(10.dp))
                Text(t("donate.why"), style = Yozma.Body)
                Spacer(Modifier.height(10.dp))
                Text(t("donate.where"), style = Yozma.Body)
                Spacer(Modifier.height(10.dp))
                Text(t("donate.phone"), style = Yozma.Body)
                Spacer(Modifier.height(10.dp))
                Text(t("donate.controlSetup"), style = Yozma.Body)
                Spacer(Modifier.height(14.dp))
                Text(
                    t("link.privacy"),
                    style = Yozma.Label.copy(color = Yozma.Green),
                    modifier = Modifier.clickable { actions.openUrl(PRIVACY) },
                )
            }
        },
        bottom = {
            PrimaryButton(t("donate.agree")) {
                actions.setVoiceDonation(true)
                actions.goTo(Step.MICROPHONE)
            }
            Spacer(Modifier.height(12.dp))
            SecondaryButton(t("common.notNow")) { actions.goTo(Step.MICROPHONE) }
        },
    )
}

@Composable
private fun Section(title: String, body: String) {
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text(title, style = Yozma.Label)
        Text(body, style = Yozma.Body)
    }
}

@Composable
private fun Guide(actions: Actions) {
    val context = androidx.compose.ui.platform.LocalContext.current
    // Settings is in front most of the time, so this looks again every second: on as soon as
    // Android has actually started the service, and "on but not running" said plainly.
    var stuck by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        while (true) {
            if (app.yozma.Permissions.accessibility(context) && app.yozma.YozmaAccessibilityService.instance != null) {
                actions.goTo(Step.BATTERY)
                break
            }
            stuck = app.yozma.Permissions.accessibilityStuck(context)
            kotlinx.coroutines.delay(1_000)
        }
    }
    Page(
        content = {
            Spacer(Modifier.height(24.dp))
            Text(t("guide.title"), style = Yozma.Title)
            Spacer(Modifier.height(20.dp))
            if (stuck) {
                CardBox(color = Yozma.Notice, padding = 16.dp) {
                    Text(t("stuck.title"), style = Yozma.Label)
                    Spacer(Modifier.height(6.dp))
                    Text(t("stuck.body"), style = Yozma.Body)
                    Spacer(Modifier.height(10.dp))
                    Text(
                        t("guide.autostartOpen"),
                        style = Yozma.Label.copy(color = Yozma.Green),
                        modifier = Modifier.clickable { actions.openAutostart() },
                    )
                    Spacer(Modifier.height(10.dp))
                    Text(
                        t("stuck.continue"),
                        style = Yozma.Small,
                        modifier = Modifier.clickable { actions.goTo(Step.BATTERY) },
                    )
                }
                Spacer(Modifier.height(20.dp))
            } else if (app.yozma.Permissions.isXiaomi()) {
                // Xiaomi starts no app for its service without Autostart: asked first, before the switch.
                GuideStep(t("guide.autostartTitle"), t("guide.autostart")) {
                    Text(
                        t("guide.autostartOpen"),
                        style = Yozma.Label.copy(color = Yozma.Green),
                        modifier = Modifier.clickable { actions.openAutostart() },
                    )
                }
            }
            GuideStep(t("guide.restrictedTitle"), t("guide.restricted")) {
                Text(
                    t("guide.openDetails"),
                    style = Yozma.Label.copy(color = Yozma.Green),
                    modifier = Modifier.clickable { actions.openAppDetails() },
                )
            }
            GuideStep("1", t("guide.step1"))
            GuideStep("2", t("guide.step2")) { SettingRow("Yozma", on = true) }
            GuideStep("3", t("guide.step3")) { SettingRow(t("guide.shortcut"), on = false) }
            GuideStep("4", t("guide.step4"))
        },
        bottom = { PrimaryButton(t("guide.open")) { actions.openAccessibilitySettings() } },
    )
}

@Composable
private fun GuideStep(number: String, text: String, extra: (@Composable () -> Unit)? = null) {
    Column(Modifier.padding(bottom = 18.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(if (number.length == 1) "$number. $text" else number, style = if (number.length == 1) Yozma.Body else Yozma.Label)
        if (number.length != 1) Text(text, style = Yozma.Body)
        extra?.invoke()
    }
}

/** A real switch standing in for the one in Android's settings, so the person knows what to look for. */
@Composable
private fun SettingRow(label: String, on: Boolean) {
    Row(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(16.dp))
            .background(Yozma.Paper)
            .border(1.dp, Yozma.Line, RoundedCornerShape(16.dp))
            .padding(horizontal = 16.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, style = Yozma.Body, modifier = Modifier.weight(1f))
        Switch(
            checked = on,
            onCheckedChange = null,
            colors = SwitchDefaults.colors(checkedTrackColor = Yozma.Green, checkedThumbColor = Yozma.Cream),
        )
    }
}

@Composable
private fun Battery(actions: Actions) {
    Page(
        art = R.drawable.art_banner_home,
        content = {
            Spacer(Modifier.height(24.dp))
            Text(t("battery.title"), style = Yozma.Title)
            Spacer(Modifier.height(16.dp))
            Text(t("battery.body"), style = Yozma.Body)
            app.yozma.Permissions.brandAdvice()?.let {
                Spacer(Modifier.height(16.dp))
                Text(it, style = Yozma.Body.copy(color = Yozma.Green))
                Spacer(Modifier.height(8.dp))
                Text(
                    t("guide.openDetails"),
                    style = Yozma.Label.copy(color = Yozma.Green),
                    modifier = Modifier.clickable { actions.openAppDetails() },
                )
            }
        },
        bottom = {
            PrimaryButton(t("common.allow")) {
                actions.requestNotifications()
                actions.openBatterySettings()
            }
            Spacer(Modifier.height(12.dp))
            SecondaryButton(t("common.skip")) { actions.goTo(Step.TRY) }
        },
    )
}

@Composable
private fun Try(actions: Actions) {
    var text by remember { mutableStateOf("") }
    val context = androidx.compose.ui.platform.LocalContext.current
    // The floating button for one who chose it, or who has no keyboard of Yozma's yet.
    LaunchedEffect(Unit) {
        if (app.yozma.Prefs(context).wanted || !app.yozma.Permissions.keyboardChosen(context)) actions.startBubble()
    }
    Page(
        content = {
            Spacer(Modifier.height(32.dp))
            Text(t("try.title"), style = Yozma.Title)
            Spacer(Modifier.height(16.dp))
            // On the keyboard when it is the one in use; the floating button's words otherwise.
            val keyboard = app.yozma.Permissions.keyboardChosen(context)
            Text(if (keyboard) t("try.bodyKeyboard") else t("try.body"), style = Yozma.Body)
            Spacer(Modifier.height(20.dp))
            // A platform EditText, not a Compose field: Android's "focused input" query, which the
            // button relies on, finds it the same way it finds the fields in Telegram or WhatsApp.
            AndroidView(
                factory = { context ->
                    EditText(context).apply {
                        gravity = Gravity.TOP or Gravity.START
                        background = null
                        textSize = 16f
                        setTextColor(Yozma.Ink.toArgb())
                        typeface = ResourcesCompat.getFont(context, R.font.onest_regular)
                        hint = t("try.hint")
                        doAfterTextChanged { text = it?.toString().orEmpty() }
                    }
                },
                modifier = Modifier
                    .fillMaxWidth()
                    .height(160.dp)
                    .clip(RoundedCornerShape(16.dp))
                    .background(Yozma.Paper)
                    .border(1.dp, Yozma.LineStrong, RoundedCornerShape(16.dp))
                    .padding(10.dp),
            )
        },
        bottom = { PrimaryButton(if (text.isBlank()) t("try.later") else t("try.done")) { actions.finishSetup() } },
    )
}

/** The four interface languages, each in its own words, so anyone can find theirs. */
@Composable
fun LanguagePicker() {
    val context = androidx.compose.ui.platform.LocalContext.current
    // Two by two: four names in one row do not fit a narrow phone ("Oʻzbekcha" broke its chip).
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Lang.entries.chunked(2).forEach { pair ->
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                pair.forEach { lang ->
                    val chosen = I18n.lang == lang
                    Box(
                        Modifier
                            .weight(1f)
                            .clip(RoundedCornerShape(16.dp))
                            .background(if (chosen) Yozma.Green else Yozma.Paper)
                            .border(1.dp, if (chosen) Yozma.Green else Yozma.Line, RoundedCornerShape(16.dp))
                            .clickable { I18n.choose(context, lang) }
                            .padding(vertical = 11.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(lang.selfName, style = Yozma.Label.copy(fontSize = 15.sp, color = if (chosen) Yozma.Cream else Yozma.Ink))
                    }
                }
            }
        }
    }
}

/** The desktop's two values for the dictation language, exactly. */
fun speechLanguages(russian: Boolean) = if (russian) listOf("ru-RU", "en-US") else listOf("uz-UZ", "en-US")

/**
 * What one speaks, as dictation languages: all three first, then each alone. Uzbek and Russian keep
 * the desktop's values (with English along) so that a choice made there reads the same here.
 */
val SPEECH_CHOICES = listOf(
    listOf("uz-UZ", "ru-RU", "en-US"),
    speechLanguages(russian = false),
    listOf("en-US"),
    speechLanguages(russian = true),
)
const val SPEECH_RUSSIAN = 3

/** Each language's model on the phone, in megabytes as it sits there, rounded. */
const val SPEECH_MODEL_MB = 39

/** The dictation languages for what was ticked in setup: Uzbek first when both are. Null for none. */
fun speechLanguagesFor(uzbek: Boolean, russian: Boolean): List<String>? = when {
    uzbek && russian -> SPEECH_CHOICES[0]
    uzbek -> speechLanguages(russian = false)
    russian -> speechLanguages(russian = true)
    else -> null
}

fun speechChoiceLabels() = listOf(t("speech.all"), t("lang.uz"), t("lang.en"), t("lang.ru"))

/** Which of the choices a saved list is, for anything set before the list existed too. */
fun speechChoiceOf(languages: List<String>): Int {
    SPEECH_CHOICES.indexOf(languages).takeIf { it >= 0 }?.let { return it }
    val first = languages.firstOrNull().orEmpty()
    return when {
        first.startsWith("ru") -> SPEECH_RUSSIAN
        first.startsWith("en") -> 2
        languages.any { it.startsWith("ru") } -> 0
        else -> 1
    }
}

const val PRIVACY = "https://yozma.app/privacy"
const val TERMS = "https://yozma.app/terms"
