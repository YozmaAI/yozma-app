package app.yozma.keyboard

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Intent
import android.content.res.Configuration
import android.inputmethodservice.InputMethodService
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.os.VibrationEffect
import android.os.Vibrator
import android.text.InputType
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.ExtractedTextRequest
import android.view.inputmethod.InputMethodManager
import android.view.inputmethod.InputMethodSubtype
import android.provider.Settings
import androidx.compose.ui.platform.ComposeView
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.ViewModelStoreOwner
import androidx.lifecycle.setViewTreeLifecycleOwner
import androidx.lifecycle.setViewTreeViewModelStoreOwner
import androidx.savedstate.SavedStateRegistry
import androidx.savedstate.SavedStateRegistryController
import androidx.savedstate.SavedStateRegistryOwner
import androidx.savedstate.setViewTreeSavedStateRegistryOwner
import app.yozma.BubbleService
import app.yozma.Core
import app.yozma.Diag
import app.yozma.Dictation
import app.yozma.EXTRA_ASK_MIC
import app.yozma.MainActivity
import app.yozma.Permissions
import app.yozma.Recorder
import app.yozma.core.BubbleAction
import app.yozma.core.BubbleState
import app.yozma.core.FieldProblem
import app.yozma.core.FieldTarget
import app.yozma.core.InsertResult
import app.yozma.core.LearnedWordInfo
import app.yozma.core.MicProblem
import app.yozma.core.findWordFixes
import app.yozma.ui.I18n
import app.yozma.ui.t
import java.text.BreakIterator
import kotlin.math.abs

/**
 * Yozma's own keyboard. Android hands a keyboard the field it types into, so dictation needs no
 * accessibility service, no drawing over other apps and no foreground service: only the microphone,
 * which the app asks for. The microphone sits at the top right; a tap listens until done, and the
 * space bar held listens until it is let go. The words go in through the InputConnection, shown
 * while they are heard on plans with live text, and the field is watched for a minute afterwards
 * so a fixed word can teach the dictionary.
 *
 * Drawn with Compose. An input method is a service, not an activity, so it is its own lifecycle,
 * saved-state and view-model owner and hangs itself on its window's views, which is all Compose
 * looks for. Compose rather than Views because the rest of the app and its look are Compose, and
 * the keys, the long-press choices and the voice panel are far shorter to write there.
 */
class YozmaKeyboard : InputMethodService(), LifecycleOwner, ViewModelStoreOwner, SavedStateRegistryOwner, KeyboardActions {
    private val registry = LifecycleRegistry(this)
    private val store = ViewModelStore()
    private val saved = SavedStateRegistryController.create(this)

    override val lifecycle: Lifecycle get() = registry
    override val viewModelStore: ViewModelStore get() = store
    override val savedStateRegistry: SavedStateRegistry get() = saved.savedStateRegistry

    private val main = Handler(Looper.getMainLooper())
    private val ui = KeyboardState()
    private val surface = KeyboardSurface()
    private val composer = Composer()
    private lateinit var hold: HoldToTalk
    private lateinit var prefs: KeyboardPrefs
    private var vibrate = true
    private var recorder: Recorder? = null

    /** Counts the fields this keyboard has served. A dictation belongs to the one it began in. */
    private var field = 0L
    private var fieldKey: String? = null
    private var dictationField = -1L
    private var multiLine = false

    /** The field and the text of the last dictation put in, for its undo. */
    private var lastInsert: Pair<Long, String>? = null
    /** Words said that found no field to go into, and when: the person left while they were being written. */
    private var leftOver: Pair<String, Long>? = null
    private var watch: CorrectionWatch? = null
    private var watchField = -1L
    /** Bumped to call off a watch that has not begun yet. */
    private var watchSerial = 0

    /** The words typed here, for the suggestions; saved a moment after the last change. */
    private val memory = WordMemory()
    private val saveWords = Runnable { saveTyping() }
    private var typingDirty = false
    /** The field lets the keyboard learn: not a password box, not an incognito one. */
    private var mayLearn = false
    private var lastSpaceAt = 0L
    /** Where the cursor stood, and the text before it, when a swipe from backspace began. */
    private var wordSwipe: Pair<Int, String>? = null

    private val looking = Runnable { lookAgain() }
    private val holdCheck = Runnable { holdDue() }
    private val clearNote = Runnable { ui.note = null }
    private val hideLanguage = Runnable { ui.languageChanged = false }

    override fun onCreate() {
        super.onCreate()
        saved.performRestore(null)
        registry.currentState = Lifecycle.State.CREATED
        I18n.init(this)
        // The engine's messages in the app's language, even when Android starts the keyboard first.
        I18n.syncCore(this)
        val density = resources.displayMetrics.density
        prefs = KeyboardPrefs(this)
        hold = HoldToTalk(holdMs = HOLD_MS, slopPx = 12 * density, stepPx = 14 * density)
        Dictation.attach(this, surface)
        getSystemService(ClipboardManager::class.java)?.addPrimaryClipChangedListener(clipListener)
        val saved = getSharedPreferences(TYPING_PREFS, MODE_PRIVATE)
        memory.load(saved.getString("words", "").orEmpty())
        ui.recentEmoji = saved.getString("emoji", "").orEmpty().split('\n').filter { it.isNotEmpty() }
        Diag.log("Klaviatura ishga tushdi")
    }

    override fun onCreateInputView(): View {
        window.window?.decorView?.let { decor ->
            own(decor)
            // The phone's bar at the bottom, with its back and keyboard buttons: the keys stay above it.
            ViewCompat.setOnApplyWindowInsetsListener(decor) { view, insets ->
                ui.bottomInset = bottomOf(insets)
                ViewCompat.onApplyWindowInsets(view, insets)
            }
        }
        return ComposeView(this).apply {
            own(this)
            setContent { KeyboardView(ui, this@YozmaKeyboard) }
        }
    }

    /** What Compose looks for up the view tree, since no activity is there to provide it. */
    private fun own(view: View) {
        view.setViewTreeLifecycleOwner(this)
        view.setViewTreeViewModelStoreOwner(this)
        view.setViewTreeSavedStateRegistryOwner(this)
    }

    /** Never the whole screen: sideways, Android would cover the app and leave the words out of sight. */
    override fun onEvaluateFullscreenMode(): Boolean = false

    /** The phone's own back and keyboard buttons under the keys: dark on the light keyboard, light on the dark one. */
    private fun tintSystemButtons() {
        val window = window.window ?: return
        val dark = resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
        WindowCompat.getInsetsController(window, window.decorView).isAppearanceLightNavigationBars = !dark
    }

    override fun onStartInput(attribute: EditorInfo, restarting: Boolean) {
        super.onStartInput(attribute, restarting)
        val key = "${attribute.packageName}/${attribute.fieldId}/${attribute.fieldName}"
        if (key != fieldKey) {
            endWatch()
            field++
            fieldKey = key
            lastInsert = null
        }
        val type = attribute.inputType
        ui.secret = FieldRules.secret(type)
        mayLearn = FieldRules.mayLearn(type, attribute.imeOptions) && type and InputType.TYPE_MASK_CLASS == InputType.TYPE_CLASS_TEXT
        ui.enter = Enter.action(attribute.imeOptions, type)
        multiLine = type and InputType.TYPE_MASK_CLASS == InputType.TYPE_CLASS_TEXT && type and InputType.TYPE_TEXT_FLAG_MULTI_LINE != 0
    }

    override fun onStartInputView(info: EditorInfo, restarting: Boolean) {
        super.onStartInputView(info, restarting)
        registry.currentState = Lifecycle.State.RESUMED
        hearSubtype(currentSubtype())
        vibrate = prefs.vibrate
        ui.teachHold = prefs.spaceHolds < HOLD_LESSONS
        tintSystemButtons()
        window.window?.decorView?.let { decor -> ViewCompat.getRootWindowInsets(decor)?.let { ui.bottomInset = bottomOf(it) } }
        if (!restarting) {
            ui.page = startPage(info.inputType)
            ui.choices = null
            ui.preview = null
        }
        autoShift()
        // For the word at the cursor here, not the one left behind in the last field.
        if (!composer.composing) suggest()
        showing = true
        offerLeftOver()
        BubbleService.instance?.updateVisibility()
    }

    override fun onFinishInputView(finishingInput: Boolean) {
        main.removeCallbacks(holdCheck)
        // Words already said still go in, or wait to be pasted if the field has gone with the keyboard.
        val owned = Dictation.owns(surface)
        when {
            hold.up() == HoldToTalk.Release.FINISH -> if (owned) Core.get(this).bubble(BubbleAction.HOLD_END)
            ui.voice is Voice.Listening && owned -> Core.get(this).bubble(BubbleAction.FINISH)
        }
        ui.choices = null
        ui.preview = null
        wordSwipe = null
        showing = false
        BubbleService.instance?.updateVisibility()
        registry.currentState = Lifecycle.State.CREATED
        super.onFinishInputView(finishingInput)
    }

    override fun onFinishInput() {
        // Still the old field's connection here: no preview is left behind in it.
        clearComposing()
        endWatch()
        super.onFinishInput()
    }

    override fun onDestroy() {
        if (typingDirty) saveTyping()
        getSystemService(ClipboardManager::class.java)?.removePrimaryClipChangedListener(clipListener)
        main.removeCallbacksAndMessages(null)
        recorder?.stop()
        recorder = null
        Dictation.detach(this, surface)
        showing = false
        registry.currentState = Lifecycle.State.DESTROYED
        store.clear()
        super.onDestroy()
    }

    override fun onCurrentInputMethodSubtypeChanged(newSubtype: InputMethodSubtype?) {
        super.onCurrentInputMethodSubtypeChanged(newSubtype)
        hearSubtype(newSubtype)
        ui.page = Page.LETTERS
    }

    /** Android names a language: a new one is the person's choice in its list, the old one again is not. */
    private fun hearSubtype(subtype: InputMethodSubtype?) {
        val tag = tagOf(subtype)
        val kept = prefs.choice
        val choice = kept?.named(tag) ?: LanguageChoice(KeyboardLanguage.from(tag), tag)
        if (choice != kept) prefs.choice = choice
        ui.language = choice.language
    }

    override fun onUpdateSelection(oldSelStart: Int, oldSelEnd: Int, newSelStart: Int, newSelEnd: Int, candidatesStart: Int, candidatesEnd: Int) {
        super.onUpdateSelection(oldSelStart, oldSelEnd, newSelStart, newSelEnd, candidatesStart, candidatesEnd)
        // The preview moves the cursor too; capitals follow only the person's own typing.
        if (!composer.composing) {
            autoShift()
            suggest()
        }
    }

    // ---- Suggestions -------------------------------------------------------------------------

    /** Words this person has typed before that start with the word at the cursor. */
    private fun suggest() {
        val ic = currentInputConnection
        if (ic == null || !mayLearn || ui.page != Page.LETTERS || wordSwipe != null) {
            ui.suggestions = emptyList()
            return
        }
        val before = ic.getTextBeforeCursor(48, 0) ?: ""
        val picked = memory.suggest(Words.current(before), CommonWords.of(ui.language))
        if (picked != ui.suggestions) ui.suggestions = picked
    }

    override fun pickSuggestion(word: String) {
        val ic = currentInputConnection ?: return
        val typed = Words.current(ic.getTextBeforeCursor(48, 0) ?: "")
        ic.beginBatchEdit()
        ic.deleteSurroundingText(typed.length, 0)
        ic.commitText("$word ", 1)
        ic.endBatchEdit()
        learn(word)
        lastSpaceAt = SystemClock.uptimeMillis()
        ui.shift.typed()
        ui.syncShift()
    }

    override fun hideSuggestion(word: String) {
        memory.hide(word)
        saveTypingSoon()
        ui.suggestions = ui.suggestions - word
        say(Note(t("kb.hidden", word)))
    }

    /** The word just before the cursor is finished: the next suggestions can offer it. */
    private fun learnWordBefore() {
        val ic = currentInputConnection ?: return
        learn(Words.current(ic.getTextBeforeCursor(48, 0) ?: ""))
    }

    private fun learn(word: String) {
        if (!mayLearn || ui.secret || word.length < 2) return
        memory.learn(word)
        saveTypingSoon()
    }

    private fun saveTypingSoon() {
        typingDirty = true
        main.removeCallbacks(saveWords)
        main.postDelayed(saveWords, SAVE_WORDS_MS)
    }

    private fun saveTyping() {
        typingDirty = false
        getSharedPreferences(TYPING_PREFS, MODE_PRIVATE).edit()
            .putString("words", memory.saved())
            .putString("emoji", ui.recentEmoji.joinToString("\n"))
            .apply()
    }

    override fun paste(text: String) {
        currentInputConnection?.commitText(text, 1) ?: return
        ui.page = Page.LETTERS
    }

    override fun openSettings() {
        openApp()
    }

    /** A copy made while the keyboard runs, unless the app marked it secret (a password manager). */
    private val clipListener = ClipboardManager.OnPrimaryClipChangedListener { noteClip() }

    private fun noteClip() {
        val clipboard = getSystemService(ClipboardManager::class.java) ?: return
        val clip = runCatching { clipboard.primaryClip }.getOrNull() ?: return
        val secret = Build.VERSION.SDK_INT >= 33 && clip.description?.extras?.getBoolean(ClipDescription.EXTRA_IS_SENSITIVE) == true
        if (secret || ui.secret || clip.itemCount == 0) return
        val text = clip.getItemAt(0).coerceToText(this)?.toString()?.trim().orEmpty()
        if (text.isEmpty() || text.length > MAX_CLIP) return
        ui.clips = (listOf(text) + ui.clips.filter { it != text }).take(RECENT_CLIPS)
    }

    override fun typeEmoji(text: String) {
        currentInputConnection?.commitText(text, 1) ?: return
        ui.recentEmoji = (listOf(text) + ui.recentEmoji.filter { it != text }).take(RECENT_EMOJI)
        saveTypingSoon()
    }

    // ---- Backspace swiped left: whole words ----------------------------------------------------

    override fun selectWordsBack(count: Int) {
        val ic = currentInputConnection ?: return
        val swipe = wordSwipe ?: run {
            val extracted = ic.getExtractedText(ExtractedTextRequest(), 0) ?: return
            val end = extracted.startOffset + extracted.selectionEnd
            (end to (ic.getTextBeforeCursor(400, 0) ?: "").toString()).also { wordSwipe = it }
        }
        val (end, before) = swipe
        val back = Words.backOver(before, count)
        ic.setSelection(end - back, end)
    }

    override fun endWordSwipe(delete: Boolean) {
        val (end, _) = wordSwipe ?: return
        val ic = currentInputConnection
        wordSwipe = null
        if (ic == null) return
        if (delete && !ic.getSelectedText(0).isNullOrEmpty()) ic.commitText("", 1) else ic.setSelection(end, end)
    }

    /**
     * How far up the phone's bar reaches. With gesture navigation since Android 13 the keyboard's own
     * window carries the back and switch-keyboard buttons, a bar's height tall, even where the
     * reported inset is only the thin gesture line.
     */
    private fun bottomOf(insets: WindowInsetsCompat): Int {
        val reported = maxOf(
            insets.getInsets(WindowInsetsCompat.Type.navigationBars()).bottom,
            insets.getInsets(WindowInsetsCompat.Type.tappableElement()).bottom,
        )
        val gestures = Build.VERSION.SDK_INT >= 33 && Settings.Secure.getInt(contentResolver, "navigation_mode", 0) == 2
        val buttons = (resources.displayMetrics.density * IME_BUTTONS_DP).toInt()
        return if (gestures) maxOf(reported, buttons) else reported
    }

    private fun currentSubtype(): InputMethodSubtype? = getSystemService(InputMethodManager::class.java)?.currentInputMethodSubtype

    private fun tagOf(subtype: InputMethodSubtype?): String? =
        subtype?.let { if (it.languageTag.isNotEmpty()) it.languageTag else @Suppress("DEPRECATION") it.locale }

    private fun startPage(inputType: Int): Page = when (inputType and InputType.TYPE_MASK_CLASS) {
        InputType.TYPE_CLASS_NUMBER, InputType.TYPE_CLASS_PHONE, InputType.TYPE_CLASS_DATETIME -> Page.SYMBOLS
        else -> Page.LETTERS
    }

    /** A capital where the field asks for one: at the start, and after a sentence ends. */
    private fun autoShift() {
        val info = currentInputEditorInfo ?: return
        val ic = currentInputConnection
        val text = info.inputType and InputType.TYPE_MASK_CLASS == InputType.TYPE_CLASS_TEXT
        ui.shift.auto(text && ic != null && ic.getCursorCapsMode(info.inputType) != 0)
        ui.syncShift()
    }

    // ---- Keys --------------------------------------------------------------------------------

    override fun type(text: String) {
        val ic = currentInputConnection ?: return
        // A sign after a word finishes it; a letter or the tick goes on with it.
        if (text.length == 1 && !text[0].isLetter() && text != "ʼ") learnWordBefore()
        ic.commitText(text, 1)
        ui.shift.typed()
        ui.syncShift()
    }

    override fun backspace() {
        val ic = currentInputConnection ?: return
        if (!ic.getSelectedText(0).isNullOrEmpty()) {
            ic.commitText("", 1)
            return
        }
        val before = ic.getTextBeforeCursor(16, 0)
        if (before.isNullOrEmpty()) {
            // Nothing readable before the cursor: the app may still take the key itself (a terminal).
            sendDownUpKeyEvents(KeyEvent.KEYCODE_DEL)
            return
        }
        // One letter as the eye sees it: an emoji or a letter with its accent goes whole.
        val letters = BreakIterator.getCharacterInstance().apply { setText(before.toString()) }
        val end = letters.last()
        val start = letters.preceding(end).takeIf { it != BreakIterator.DONE } ?: (end - 1)
        ic.deleteSurroundingText((end - start).coerceAtLeast(1), 0)
    }

    override fun press(kind: KeyKind) {
        when (kind) {
            KeyKind.SHIFT -> {
                ui.shift.tap(SystemClock.uptimeMillis())
                ui.syncShift()
            }
            KeyKind.SYMBOLS -> ui.page = Page.SYMBOLS
            KeyKind.MORE_SYMBOLS -> ui.page = Page.MORE_SYMBOLS
            KeyKind.LETTERS -> ui.page = Page.LETTERS
            KeyKind.ENTER -> enter()
            KeyKind.GLOBE -> nextLanguage()
            KeyKind.COMMA_EMOJI -> {
                ui.page = Page.EMOJI
                ui.suggestions = emptyList()
            }
            KeyKind.CLIPBOARD -> {
                ui.page = Page.CLIPBOARD
                ui.suggestions = emptyList()
            }
            KeyKind.CHAR, KeyKind.SPACE, KeyKind.BACKSPACE -> {}
        }
    }

    private fun enter() {
        val ic = currentInputConnection ?: return
        learnWordBefore()
        val action = Enter.code(ui.enter)
        when {
            action != null -> ic.performEditorAction(action)
            multiLine -> ic.commitText("\n", 1)
            else -> sendDownUpKeyEvents(KeyEvent.KEYCODE_ENTER)
        }
    }

    /**
     * The next of Yozma's own languages, as the globe does on Gboard. Android's list of languages is
     * not asked: it has only the phone's own one on until the person finds it deep in Settings. Another
     * keyboard is a hold of the globe away.
     */
    private fun nextLanguage() {
        val choice = (prefs.choice ?: LanguageChoice(ui.language, tagOf(currentSubtype()))).next()
        prefs.choice = choice
        ui.language = choice.language
        ui.page = Page.LETTERS
        ui.suggestions = emptyList()
        // The space bar names the language for a moment, in place of its hint.
        ui.languageChanged = true
        main.removeCallbacks(hideLanguage)
        main.postDelayed(hideLanguage, LANGUAGE_SHOWN_MS)
    }

    override fun pickKeyboard() {
        getSystemService(InputMethodManager::class.java)?.showInputMethodPicker()
    }

    override fun openApp() {
        startActivity(Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    // ---- The space bar -----------------------------------------------------------------------

    override fun spaceDown() {
        hold.down(SystemClock.uptimeMillis())
        main.removeCallbacks(holdCheck)
        main.postDelayed(holdCheck, HOLD_MS)
    }

    private fun holdDue() {
        if (!hold.holdDue(SystemClock.uptimeMillis()) || !startDictation(BubbleAction.HOLD_START)) return
        hold.started()
        if (ui.teachHold) {
            prefs.spaceHolds++
            ui.teachHold = prefs.spaceHolds < HOLD_LESSONS
        }
    }

    override fun spaceMove(dx: Float) {
        val steps = hold.move(dx)
        if (steps == 0) return
        val key = if (steps > 0) KeyEvent.KEYCODE_DPAD_RIGHT else KeyEvent.KEYCODE_DPAD_LEFT
        repeat(abs(steps)) { sendDownUpKeyEvents(key) }
    }

    override fun spaceUp() {
        main.removeCallbacks(holdCheck)
        when (hold.up()) {
            HoldToTalk.Release.FINISH -> Core.get(this).bubble(BubbleAction.HOLD_END)
            // Not `type`: a space should not use up a shift tapped for the next word.
            HoldToTalk.Release.SPACE -> space()
            HoldToTalk.Release.NONE -> {}
        }
    }

    /** A space, or with a second one quickly after a word, a full stop and a space, as on Gboard. */
    private fun space() {
        val ic = currentInputConnection ?: return
        learnWordBefore()
        val now = SystemClock.uptimeMillis()
        val before = ic.getTextBeforeCursor(2, 0) ?: ""
        if (Words.doubleSpaceMakesStop(before, now - lastSpaceAt)) {
            ic.beginBatchEdit()
            ic.deleteSurroundingText(1, 0)
            ic.commitText(". ", 1)
            ic.endBatchEdit()
            lastSpaceAt = 0L
        } else {
            ic.commitText(" ", 1)
            lastSpaceAt = now
        }
    }

    override fun spaceCancel() {
        main.removeCallbacks(holdCheck)
        if (hold.up() == HoldToTalk.Release.FINISH && Dictation.owns(surface)) Core.get(this).bubble(BubbleAction.HOLD_END)
    }

    // ---- Dictation ---------------------------------------------------------------------------

    override fun mic() {
        when (ui.voice) {
            is Voice.Listening -> Core.get(this).bubble(BubbleAction.FINISH)
            Voice.Processing -> {}
            Voice.Idle -> startDictation(BubbleAction.START)
        }
    }

    override fun finishVoice() {
        Core.get(this).bubble(BubbleAction.FINISH)
    }

    override fun cancelVoice() {
        Core.get(this).bubble(BubbleAction.CANCEL)
    }

    /** False, with the reason in the top bar, when a dictation cannot start here. */
    private fun startDictation(action: BubbleAction): Boolean {
        if (ui.secret) {
            say(Note(t("kb.secret")))
            return false
        }
        if (!Permissions.microphone(this)) {
            askForMicrophone()
            return false
        }
        if (currentInputConnection == null) return false
        if (!Dictation.claim(surface)) {
            say(Note(t("kb.busy")))
            return false
        }
        endWatch()
        leftOver = null
        dictationField = field
        ui.note = null
        Core.get(this).bubble(action)
        return true
    }

    /** The keyboard cannot ask for a permission itself: Yozma's own screen does, then comes back here. */
    private fun askForMicrophone() {
        say(Note(t("kb.micNeeded")))
        startActivity(
            Intent(this, MainActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                .putExtra(EXTRA_ASK_MIC, true),
        )
    }

    /** One run of words straight into the field: replacing the preview if there is one. */
    private fun put(target: FieldTarget?, text: String): InsertResult {
        val away = target != null && target.windowId != field
        val ic = currentInputConnection
        val info = currentInputEditorInfo
        if (away || ic == null || info == null) {
            leftOver = text to SystemClock.uptimeMillis()
            return InsertResult.Refused(if (away) FieldProblem.FOCUS_CHANGED else FieldProblem.NOT_EDITABLE)
        }
        if (FieldRules.secret(info.inputType)) {
            clearComposing()
            return InsertResult.Refused(FieldProblem.PASSWORD)
        }
        val edit = composer.commit(text) { ic.getTextBeforeCursor(1, 0)?.lastOrNull() }
        ic.beginBatchEdit()
        val done = ic.commitText(edit.text, 1)
        ic.endBatchEdit()
        if (!done) {
            Diag.log("Klaviatura: matn kirmadi (${info.packageName})")
            leftOver = text to SystemClock.uptimeMillis()
            return InsertResult.Failed
        }
        lastInsert = field to edit.text
        startWatch(text)
        return InsertResult.Inserted(false)
    }

    /**
     * Words said just before the person left, to the home screen or another app, went nowhere but the
     * history. The next field the keyboard opens in offers to take them, once, and never a password box.
     */
    private fun offerLeftOver() {
        val (text, since) = leftOver ?: return
        if (ui.secret) return
        leftOver = null
        if (SystemClock.uptimeMillis() - since > LEFT_OVER_MS) return
        say(
            Note(t("kb.leftOver"), t("kb.insert")) {
                ui.note = null
                currentInputConnection?.let { ic ->
                    val edit = Composer().commit(text) { ic.getTextBeforeCursor(1, 0)?.lastOrNull() }
                    ic.commitText(edit.text, 1)
                }
            },
            LONG_NOTE_MS,
        )
    }

    /** The words heard so far, as composing text the field underlines; empty takes them away. */
    private fun showLive(text: String) {
        if (dictationField != field || ui.voice !is Voice.Listening && text.isNotEmpty()) return
        val ic = currentInputConnection ?: return
        when (val edit = composer.live(text) { ic.getTextBeforeCursor(1, 0)?.lastOrNull() }) {
            is Composer.Edit.Compose -> ic.setComposingText(edit.text, 1)
            Composer.Edit.Clear -> {
                ic.setComposingText("", 1)
                ic.finishComposingText()
            }
            else -> {}
        }
    }

    /** Takes a preview away, but only from the field it was written in. */
    private fun clearComposing() {
        if (composer.clear() == null || dictationField != field) return
        currentInputConnection?.let {
            it.setComposingText("", 1)
            it.finishComposingText()
        }
    }

    /** Undo: only while the text before the cursor is still exactly what went in. */
    private fun takeBack(target: FieldTarget): Boolean {
        val (at, text) = lastInsert ?: return false
        if (target.windowId != at || at != field) return false
        val ic = currentInputConnection ?: return false
        if (ic.getTextBeforeCursor(text.length, 0)?.toString() != text) return false
        dropWatch()
        ic.deleteSurroundingText(text.length, 0)
        lastInsert = null
        return true
    }

    private fun copyText(text: String): Boolean = runCatching {
        getSystemService(ClipboardManager::class.java)?.setPrimaryClip(ClipData.newPlainText("Yozma", text)) != null
    }.getOrDefault(false)

    private fun showState(state: BubbleState) {
        ui.voice = when (state) {
            is BubbleState.Listening -> Voice.Listening(state.handsFree, state.warning)
            is BubbleState.Processing -> Voice.Processing
            else -> Voice.Idle
        }
        if (ui.voice == Voice.Idle) {
            clearComposing()
            ui.level = 0f
        }
        when (state) {
            is BubbleState.Inserted -> say(Note(t("kb.written"), state.undo) { act(BubbleAction.UNDO) })
            is BubbleState.Cancelled -> say(Note(t("kb.cancelled"), state.restore) { act(BubbleAction.RESTORE) })
            is BubbleState.TextReady -> when {
                leftOver == null -> say(Note(state.message, t("kb.copy")) { act(BubbleAction.COPY) }, LONG_NOTE_MS)
                // Already in another field: it can have them now. Closed: when the keyboard next opens.
                showing -> offerLeftOver()
            }
            is BubbleState.Failed -> if (state.canRetry) {
                say(Note(state.message, t("kb.retry")) { act(BubbleAction.RETRY) }, LONG_NOTE_MS)
            } else {
                say(Note(state.message), LONG_NOTE_MS)
            }
            is BubbleState.Notice -> say(Note(state.message))
            else -> {}
        }
    }

    /** A button in a note: the engine acts on the keyboard's own last dictation. */
    private fun act(action: BubbleAction) {
        ui.note = null
        if (Dictation.claim(surface)) Core.get(this).bubble(action)
    }

    private fun say(note: Note, ms: Long = NOTE_MS) {
        ui.note = note
        main.removeCallbacks(clearNote)
        main.postDelayed(clearNote, ms)
    }

    private fun openMicrophone() {
        val core = Core.get(this)
        if (!Permissions.microphone(this)) {
            core.audioFailed(MicProblem.DENIED)
            askForMicrophone()
            return
        }
        val rec = Recorder(
            onChunk = { chunk -> core.pushAudio(chunk.toList()) },
            onSilenced = {
                Diag.log("Klaviatura: tizim mikrofonni jim qildi")
                core.audioFailed(MicProblem.SILENCED)
            },
        )
        if (!rec.start()) {
            Diag.log("Klaviatura: mikrofon ochilmadi: ${rec.error}")
            core.audioFailed(MicProblem.BUSY)
            return
        }
        recorder = rec
        core.audioOpened()
    }

    private fun closeMicrophone() {
        recorder?.stop()
        recorder = null
    }

    /**
     * A light tick under a key, on the keyboard's own switch: the view's own feedback is silent on
     * phones where touch feedback is off, and then nothing says the key was pressed.
     */
    override fun tick() {
        if (!vibrate) return
        val vibrator = getSystemService(Vibrator::class.java) ?: return
        if (!vibrator.hasVibrator()) return
        val effect = if (Build.VERSION.SDK_INT >= 29) VibrationEffect.createPredefined(VibrationEffect.EFFECT_TICK)
            else VibrationEffect.createOneShot(10, VibrationEffect.DEFAULT_AMPLITUDE)
        vibrator.vibrate(effect)
    }

    private fun buzz() {
        val vibrator = getSystemService(Vibrator::class.java) ?: return
        if (vibrator.hasVibrator()) vibrator.vibrate(VibrationEffect.createOneShot(20, VibrationEffect.DEFAULT_AMPLITUDE))
    }

    // ---- Learning from a fixed word ------------------------------------------------------------

    /**
     * After a dictation goes in, the field is read a moment later and then every second for about
     * a minute, through this keyboard's own connection to it. A fix the person makes and then
     * sends (the field empties), or leaves, is what the dictionary learns from, through the same
     * core functions the desktop uses. Never a password box, never a field that asks not to be
     * learned from, never another field; the field's text is kept nowhere.
     */
    private fun startWatch(inserted: String) {
        endWatch()
        val text = inserted.trim()
        if (text.isEmpty() || text.length > LONGEST || !mayLearnHere()) return
        val serial = ++watchSerial
        val at = field
        main.postDelayed({
            if (serial != watchSerial || at != field) return@postDelayed
            val before = readField() ?: return@postDelayed
            if (!evened(before).contains(evened(text))) return@postDelayed
            watch = CorrectionWatch(text, before) { heard, old, now -> findWordFixes(heard, old, now).size }
            watchField = at
            main.postDelayed(looking, LOOK_EVERY_MS)
        }, FIRST_LOOK_MS)
    }

    private fun lookAgain() {
        val current = watch ?: return
        val now = if (watchField == field) readField() else null
        when (val verdict = current.look(now)) {
            CorrectionWatch.Verdict.Watching -> main.postDelayed(looking, LOOK_EVERY_MS)
            is CorrectionWatch.Verdict.Learn -> {
                watch = null
                learn(verdict)
            }
            CorrectionWatch.Verdict.Nothing -> watch = null
        }
    }

    /** The field was left, the keyboard closed or a new dictation began: learn from what was seen. */
    private fun endWatch() {
        watchSerial++
        main.removeCallbacks(looking)
        val current = watch ?: return
        watch = null
        (current.end() as? CorrectionWatch.Verdict.Learn)?.let(::learn)
    }

    /** Undo took the dictation back: nothing to learn from it. */
    private fun dropWatch() {
        watchSerial++
        main.removeCallbacks(looking)
        watch = null
    }

    private fun mayLearnHere(): Boolean {
        val info = currentInputEditorInfo ?: return false
        return FieldRules.mayLearn(info.inputType, info.imeOptions)
    }

    /** The text around the cursor, or null where it may not be read. */
    private fun readField(): String? {
        if (!mayLearnHere()) return null
        val ic = currentInputConnection ?: return null
        val before = ic.getTextBeforeCursor(AROUND, 0) ?: return null
        val selected = ic.getSelectedText(0) ?: ""
        val after = ic.getTextAfterCursor(AROUND, 0) ?: ""
        return "$before$selected$after"
    }

    private fun learn(found: CorrectionWatch.Verdict.Learn) {
        Core.run(this, { it.learnFromField(found.inserted, found.before, found.after) }) { result ->
            result.onSuccess { words -> if (words.isNotEmpty()) sayLearned(words) }
                .onFailure { Diag.log("Klaviatura: söz örganilmadi: ${it.javaClass.simpleName}") }
        }
    }

    private fun sayLearned(words: List<LearnedWordInfo>) {
        val names = words.joinToString(", ") { it.term }
        say(
            Note(t("kb.learned", names), t("kb.undo")) {
                ui.note = null
                Core.run(this, { core -> words.forEach { core.unlearnWord(it.term, it.heard) } }) {}
            },
            LONG_NOTE_MS,
        )
    }

    private fun evened(text: String) = text.trim().split(WHITE).joinToString(" ")

    // ---- The engine's screen and microphone ------------------------------------------------

    /** The keyboard as the dictation engine sees it. The engine calls from its own thread. */
    private inner class KeyboardSurface : Dictation.Surface {
        override fun captureTarget(): FieldTarget? = Dictation.onMain(null) {
            val info = currentInputEditorInfo
            if (info == null || currentInputConnection == null || FieldRules.secret(info.inputType)) null else FieldTarget(info.packageName ?: "?", field)
        }

        override fun insert(target: FieldTarget?, text: String): InsertResult = Dictation.onMain(InsertResult.Failed) { put(target, text) }

        override fun copy(text: String): Boolean = Dictation.onMain(false) { copyText(text) }

        override fun undo(target: FieldTarget): Boolean = Dictation.onMain(false) { takeBack(target) }

        // The engine's own watch reads the field through this; the keyboard watches its field itself
        // (startWatch), so here there is nothing to read and the engine's watch stops at once.
        override fun readField(target: FieldTarget): String? = null

        override fun show(state: BubbleState) {
            main.post { showState(state) }
        }

        override fun level(level: Float) {
            main.post { ui.level = level }
        }

        override fun live(text: String) {
            main.post { showLive(text) }
        }

        override fun cue(start: Boolean) {
            main.post { buzz() }
        }

        override fun openApp(reason: String) {
            Diag.log("Klaviatura: ilovani ochish: $reason")
            main.post { this@YozmaKeyboard.openApp() }
        }

        override fun open() {
            main.post { openMicrophone() }
        }

        override fun close() {
            main.post { closeMicrophone() }
        }
    }

    companion object {
        private const val HOLD_MS = 300L
        /** The space bar says it can be held until it has been, this many times. */
        private const val HOLD_LESSONS = 3
        private const val LANGUAGE_SHOWN_MS = 1_500L
        private const val TYPING_PREFS = "keyboard_typing"
        private const val SAVE_WORDS_MS = 2_000L
        private const val RECENT_EMOJI = 32
        private const val RECENT_CLIPS = 10
        private const val IME_BUTTONS_DP = 48
        private const val MAX_CLIP = 2_000
        private const val NOTE_MS = 5_000L
        private const val LONG_NOTE_MS = 8_000L
        /** After this long, words left over are old news. */
        private const val LEFT_OVER_MS = 5 * 60_000L
        private const val FIRST_LOOK_MS = 1_200L
        private const val LOOK_EVERY_MS = 1_000L
        /** A snippet's body or a long passage is not where words get misheard (as in the core). */
        private const val LONGEST = 2_000
        /** How much of the field around the cursor a look reads, on each side. */
        private const val AROUND = 4_000
        private val WHITE = Regex("\\s+")

        /** Up on screen right now: the floating button keeps out of the way meanwhile. */
        @Volatile
        var showing = false
            private set
    }
}
