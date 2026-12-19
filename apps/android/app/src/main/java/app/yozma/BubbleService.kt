package app.yozma

import android.Manifest
import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.graphics.PixelFormat
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.SystemClock
import android.os.VibrationEffect
import android.os.Vibrator
import android.provider.Settings
import android.animation.ValueAnimator
import android.view.Gravity
import android.view.MotionEvent
import android.view.animation.DecelerateInterpolator
import android.view.ViewConfiguration
import android.view.WindowManager
import app.yozma.core.BubbleAction
import app.yozma.core.BubbleState
import app.yozma.core.FieldTarget
import app.yozma.core.InsertResult
import app.yozma.core.MicProblem
import app.yozma.core.Microphone
import app.yozma.core.Screen
import app.yozma.ui.I18n
import app.yozma.ui.t
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.math.abs

/**
 * Keeps the floating button over other apps and is the dictation engine's screen and microphone.
 * The engine (Rust, its own thread) decides what happens; this only shows it and carries it out.
 * Everything touching views or the accessibility service runs on the main thread.
 */
class BubbleService : Service() {
    private lateinit var windows: WindowManager
    private lateinit var prefs: Prefs
    private lateinit var params: WindowManager.LayoutParams
    private val main = Handler(Looper.getMainLooper())
    private var bubble: BubbleView? = null
    private var attached = false
    private var recorder: Recorder? = null
    private var state: BubbleState = BubbleState.Idle
    private var engineStarted = false
    /** Whether the foreground service holds the microphone type right now. */
    private var micType = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        windows = getSystemService(WINDOW_SERVICE) as WindowManager
        prefs = Prefs(this)
        I18n.init(this)
        val channel = NotificationChannel(CHANNEL, t("notify.channel"), NotificationManager.IMPORTANCE_LOW)
        getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            prefs.wanted = false
            goForeground(microphone = false)
            stopSelf()
            return START_NOT_STICKY
        }
        // Started by Android (a restart, an update, a reboot) rather than from a screen the person is
        // looking at: the microphone type asked for now would be granted but silent on Android 12-13,
        // so it is left for the first tap, which asks again (see openMicrophone).
        val unseen = intent == null || intent.getBooleanExtra(EXTRA_UNSEEN, false)
        if (!unseen) prefs.wanted = true
        if (!goForeground(microphone = !prefs.modeB && !unseen)) {
            stopSelf()
            return START_NOT_STICKY
        }
        if (bubble == null) createBubble()
        instance = this
        YozmaAccessibilityService.fieldListener = { updateVisibility() }
        updateVisibility()
        if (!engineStarted) {
            engineStarted = true
            Core.run(this, { core -> core.startEngine(PhoneScreen(), PhoneMicrophone()) }) { result ->
                result.onFailure { Diag.log("Engine ishga tushmadi: ${it.javaClass.simpleName}") }
            }
        }
        Diag.log("Xizmat ishga tushdi, usul ${if (prefs.modeB) "B" else "A"}")
        return START_STICKY
    }

    override fun onDestroy() {
        recorder?.stop()
        recorder = null
        if (attached) windows.removeView(bubble)
        attached = false
        bubble = null
        YozmaAccessibilityService.fieldListener = null
        if (instance === this) instance = null
        // Off the main thread: the engine may be waiting on it to finish an insertion.
        if (engineStarted) Core.run(this, { it.stopEngine() }) {}
        Diag.log("Xizmat to'xtadi")
        super.onDestroy()
    }

    // ---- The engine's screen -----------------------------------------------------------------

    /** Runs `work` on the main thread and waits for it. Never called from the main thread. */
    private fun <T> onMain(fallback: T, work: () -> T): T {
        var result = fallback
        val done = CountDownLatch(1)
        main.post {
            try {
                result = work()
            } finally {
                done.countDown()
            }
        }
        // Bounded, so a stuck main thread can never hold the engine forever.
        if (!done.await(3, TimeUnit.SECONDS)) Diag.log("Asosiy oqim javob bermadi")
        return result
    }

    private inner class PhoneScreen : Screen {
        override fun captureTarget(): FieldTarget? = onMain(null) { YozmaAccessibilityService.instance?.captureTarget() }

        override fun insert(target: FieldTarget?, text: String): InsertResult =
            onMain(InsertResult.Failed) { YozmaAccessibilityService.instance?.insert(target, text) ?: InsertResult.Failed }

        override fun copy(text: String): Boolean = onMain(false) { YozmaAccessibilityService.instance?.copy(text) ?: false }

        override fun undo(target: FieldTarget): Boolean = onMain(false) { YozmaAccessibilityService.instance?.undo(target) ?: false }

        override fun readField(target: FieldTarget): String? = onMain<String?>(null) { YozmaAccessibilityService.instance?.readField(target) }

        override fun show(state: BubbleState) {
            main.post { showState(state) }
        }

        override fun level(level: Float) {
            bubble?.pushLevel(level)
        }

        override fun live(text: String) {
            main.post { showLive(text) }
        }

        override fun cue(start: Boolean) {
            main.post { buzz() }
        }

        override fun openApp(reason: String) {
            Diag.log("Ilovani ochish: $reason")
            // Allowed from the background: the app holds "display over other apps".
            main.post {
                startActivity(Intent(this@BubbleService, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            }
        }
    }

    private inner class PhoneMicrophone : Microphone {
        override fun open() {
            main.post { openMicrophone() }
        }

        override fun close() {
            main.post { closeMicrophone() }
        }
    }

    private fun openMicrophone() {
        val core = Core.get(this)
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            Diag.log("Mikrofon ruxsati yo'q")
            core.audioFailed(MicProblem.DENIED)
            return
        }
        // Mode B asks for the microphone type only now. Mode A asked at start, but a service Android
        // restarted on its own in the background was refused it then: a tap is the moment to ask again.
        if (prefs.modeB || !micType) goForeground(microphone = true)
        val rec = Recorder(
            onChunk = { chunk -> core.pushAudio(chunk.toList()) },
            onSilenced = {
                Diag.log("Tizim mikrofonni jim qildi")
                core.audioFailed(MicProblem.SILENCED)
            },
        )
        if (!rec.start()) {
            Diag.log("Mikrofon ochilmadi: ${rec.error}")
            if (prefs.modeB) goForeground(microphone = false)
            core.audioFailed(MicProblem.BUSY)
            return
        }
        recorder = rec
        core.audioOpened()
        Diag.log("Tinglash: Android ${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT})")
    }

    private fun closeMicrophone() {
        val rec = recorder ?: return
        rec.stop()
        recorder = null
        if (prefs.modeB) goForeground(microphone = false)
        Diag.log("Mikrofon yopildi, eng baland ${rec.peak}${rec.error?.let { ", xato $it" } ?: ""}")
    }

    /** The pill widens once when the first words come and narrows when they are gone. */
    private fun showLive(text: String) {
        val view = bubble ?: return
        if (state !is BubbleState.Listening) return
        val widened = view.live.isEmpty() != text.isEmpty()
        view.live = text
        if (widened) resize()
    }

    private fun showState(next: BubbleState) {
        state = next
        val view = bubble ?: return
        view.look = when (next) {
            is BubbleState.Idle -> BubbleView.Look.Idle
            is BubbleState.Listening -> BubbleView.Look.Listening
            is BubbleState.Processing -> BubbleView.Look.Processing
            is BubbleState.Inserted -> BubbleView.Look.Message("↶  ${next.undo}")
            is BubbleState.Cancelled -> BubbleView.Look.Message("↶  ${next.restore}")
            is BubbleState.TextReady -> BubbleView.Look.Message(next.message)
            is BubbleState.Failed -> BubbleView.Look.Message(next.message)
            is BubbleState.Notice -> BubbleView.Look.Message(next.message)
        }
        resize()
        updateVisibility()
        if (view.look is BubbleView.Look.Message) {
            // A message goes back to the plain button by itself; the engine's own timers decide
            // how long undo stays possible.
            val shown = next
            main.postDelayed({ if (state === shown) showLocalIdle() }, MESSAGE_MS)
        }
    }

    private fun showLocalIdle() {
        bubble?.look = BubbleView.Look.Idle
        resize()
        updateVisibility()
    }

    private fun onTap(x: Float) {
        val view = bubble ?: return
        val action = when (val current = state) {
            is BubbleState.Idle -> BubbleAction.START
            is BubbleState.Listening -> if (view.zone(x) == BubbleView.Zone.CANCEL) BubbleAction.CANCEL else BubbleAction.FINISH
            is BubbleState.Processing -> return
            is BubbleState.Inserted -> if (view.look is BubbleView.Look.Idle) BubbleAction.START else BubbleAction.UNDO
            is BubbleState.Cancelled -> if (view.look is BubbleView.Look.Idle) BubbleAction.START else BubbleAction.RESTORE
            is BubbleState.TextReady -> if (view.look is BubbleView.Look.Idle) BubbleAction.START else BubbleAction.COPY
            is BubbleState.Failed -> when {
                view.look is BubbleView.Look.Idle -> BubbleAction.START
                current.canRetry -> BubbleAction.RETRY
                else -> BubbleAction.DISMISS
            }
            is BubbleState.Notice -> if (view.look is BubbleView.Look.Idle) BubbleAction.START else BubbleAction.DISMISS
        }
        if (action == BubbleAction.START && !readyToListen()) return
        Core.get(this).bubble(action)
    }

    /** Says why, rather than starting a dictation that cannot work. */
    private fun readyToListen(): Boolean {
        val problem = when {
            YozmaAccessibilityService.instance == null -> "Accessibility yoqilmagan"
            checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED -> "Mikrofon ruxsati yo'q"
            else -> return true
        }
        Diag.log(problem)
        buzz()
        startActivity(Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        return false
    }

    // ---- Foreground service ------------------------------------------------------------------

    /** Returns false only if the service could not become a foreground service at all. */
    private fun goForeground(microphone: Boolean): Boolean {
        val note = notification()
        val sdk = Build.VERSION.SDK_INT
        val label = if (microphone) "microphone" else if (sdk >= 34) "specialUse" else "turisiz"
        try {
            when {
                sdk >= 34 -> {
                    val type = if (microphone) {
                        ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE or ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE
                    } else {
                        ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE
                    }
                    startForeground(NOTE_ID, note, type)
                }
                // No type at all on 30-33 when the microphone is not needed: 0 is "none".
                sdk >= 30 -> startForeground(NOTE_ID, note, if (microphone) ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE else 0)
                else -> startForeground(NOTE_ID, note)
            }
            // Before Android 11 there are no types: any foreground service may record.
            micType = microphone || sdk < 30
            return true
        } catch (e: Exception) {
            Diag.log("startForeground($label): ${e.javaClass.simpleName}: ${e.message}")
        }
        if (!microphone) return false
        // The microphone type was refused: stay alive without it so the log can say so.
        return goForeground(microphone = false)
    }

    private fun notification(): Notification {
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
        )
        val stop = PendingIntent.getService(
            this, 1, Intent(this, BubbleService::class.java).setAction(ACTION_STOP), PendingIntent.FLAG_IMMUTABLE,
        )
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(android.R.drawable.ic_btn_speak_now)
            .setContentTitle(t("notify.title"))
            .setContentText(t("notify.body"))
            .setOngoing(true)
            .setContentIntent(open)
            .addAction(Notification.Action.Builder(null, t("notify.stop"), stop).build())
            .build()
    }

    // ---- The overlay -------------------------------------------------------------------------

    @SuppressLint("ClickableViewAccessibility")
    private fun createBubble() {
        val view = BubbleView(this)
        val metrics = resources.displayMetrics
        params = WindowManager.LayoutParams(
            view.widthPx(),
            view.heightPx(),
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            // Never focusable: the cursor has to stay in the field the person is typing in.
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE,
            PixelFormat.TRANSLUCENT,
        )
        // Always placed from the top left: switching sides by gravity made the button jump as a drag began.
        params.gravity = Gravity.TOP or Gravity.START
        params.x = edgeX(prefs.onRight)
        params.y = clampY(if (prefs.y >= 0) prefs.y else (metrics.heightPixels * 0.4).toInt())

        val slop = ViewConfiguration.get(this).scaledTouchSlop
        var downX = 0f
        var downY = 0f
        var startX = 0
        var startY = 0
        var downAt = 0L
        var moved = false
        // Held still on the idle button for a moment: push-to-talk, until the finger lifts.
        var holding = false
        val hold = Runnable {
            if (!moved && state is BubbleState.Idle && readyToListen()) {
                holding = true
                Core.get(this).bubble(BubbleAction.HOLD_START)
            }
        }
        view.setOnTouchListener { _, event ->
            when (event.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    downX = event.rawX
                    downY = event.rawY
                    snap?.cancel()
                    startX = params.x
                    startY = params.y
                    downAt = SystemClock.uptimeMillis()
                    moved = false
                    holding = false
                    main.postDelayed(hold, HOLD_MS)
                }
                MotionEvent.ACTION_MOVE -> {
                    val dx = event.rawX - downX
                    val dy = event.rawY - downY
                    // Once it is listening, the finger may wander; before that, moving means dragging.
                    if (!holding && !moved && (abs(dx) > slop || abs(dy) > slop)) {
                        moved = true
                        main.removeCallbacks(hold)
                    }
                    if (moved) {
                        // Under the finger, and never off the screen.
                        params.x = (startX + dx).toInt().coerceIn(0, (screenWidth() - params.width).coerceAtLeast(0))
                        params.y = clampY((startY + dy).toInt())
                        if (attached) windows.updateViewLayout(view, params)
                    }
                }
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                    main.removeCallbacks(hold)
                    when {
                        holding -> Core.get(this).bubble(BubbleAction.HOLD_END)
                        moved -> snapToEdge()
                        event.actionMasked == MotionEvent.ACTION_UP && SystemClock.uptimeMillis() - downAt < HOLD_MS -> onTap(event.x)
                    }
                    holding = false
                }
            }
            true
        }
        bubble = view
    }

    private fun edgeMargin(): Int = (4 * resources.displayMetrics.density).toInt()

    private fun screenWidth(): Int = resources.displayMetrics.widthPixels

    /** Where the button rests on a side: just off the edge. */
    private fun edgeX(right: Boolean): Int = if (right) screenWidth() - params.width - edgeMargin() else edgeMargin()

    private fun clampY(y: Int): Int = y.coerceIn(0, (resources.displayMetrics.heightPixels - params.height).coerceAtLeast(0))

    private var snap: ValueAnimator? = null

    /** Let go: it slides to the nearer side, at the height it was left, instead of jumping there. */
    private fun snapToEdge() {
        val view = bubble ?: return
        val right = params.x + params.width / 2 > screenWidth() / 2
        prefs.onRight = right
        prefs.y = params.y
        snap?.cancel()
        snap = ValueAnimator.ofInt(params.x, edgeX(right)).apply {
            duration = 260
            interpolator = DecelerateInterpolator(1.6f)
            addUpdateListener {
                params.x = it.animatedValue as Int
                if (attached) windows.updateViewLayout(view, params)
            }
            start()
        }
    }

    /** Shown over a usable text field, while a dictation is under way, or always if asked. */
    fun updateVisibility() {
        val view = bubble ?: return
        val busy = view.look !is BubbleView.Look.Idle
        val show = busy || prefs.alwaysShow || YozmaAccessibilityService.fieldActive()
        if (show && !attached) {
            if (!Settings.canDrawOverlays(this)) {
                Diag.log("Ustida ko'rsatish ruxsati yo'q, tugma chiqmaydi")
                return
            }
            windows.addView(view, params)
            attached = true
        } else if (!show && attached) {
            // Removed rather than hidden: an invisible window would still swallow touches.
            windows.removeView(view)
            attached = false
        }
    }

    private fun resize() {
        val view = bubble ?: return
        val grown = view.widthPx() - params.width
        params.width = view.widthPx()
        // On the right side it grows to the left, so its right edge stays where it was.
        if (prefs.onRight) params.x = (params.x - grown).coerceAtLeast(0)
        if (attached) windows.updateViewLayout(view, params)
    }

    private fun buzz() {
        val vibrator = getSystemService(Vibrator::class.java) ?: return
        if (vibrator.hasVibrator()) vibrator.vibrate(VibrationEffect.createOneShot(25, VibrationEffect.DEFAULT_AMPLITUDE))
    }

    companion object {
        private const val CHANNEL = "bubble"
        private const val NOTE_ID = 1
        private const val MESSAGE_MS = 5_000L
        private const val HOLD_MS = 400L
        const val ACTION_STOP = "app.yozma.STOP"
        const val EXTRA_UNSEEN = "unseen"

        @Volatile
        var instance: BubbleService? = null
            private set
    }
}
