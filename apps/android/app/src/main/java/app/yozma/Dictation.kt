package app.yozma

import android.content.Context
import android.os.Handler
import android.os.Looper
import app.yozma.core.BubbleState
import app.yozma.core.FieldTarget
import app.yozma.core.InsertResult
import app.yozma.core.Microphone
import app.yozma.core.Screen
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/**
 * The core runs one dictation engine in the process. Yozma's keyboard and the floating button both
 * need it, so neither owns it: each is a [Surface], and the engine sees this router as its one
 * screen and microphone. A dictation belongs to the surface that started it (`claim`), and every
 * call of the engine goes to that surface until the next one starts.
 */
object Dictation {
    /** The screen and microphone of one way of dictating: the keyboard, or the floating button. */
    interface Surface : Screen, Microphone

    private val surfaces = CopyOnWriteArrayList<Surface>()
    private val main = Handler(Looper.getMainLooper())

    @Volatile
    private var current: Surface? = null

    @Volatile
    private var started = false

    /** Listening or turning speech into text right now, for whichever surface. */
    @Volatile
    var busy = false
        private set

    /** Called on the main thread when a surface comes up. Starts the engine for the first one. */
    fun attach(context: Context, surface: Surface) {
        if (surface !in surfaces) surfaces.add(surface)
        if (current == null) current = surface
        if (!started) {
            started = true
            // The calls run in order on one thread, so a stop just before this one finishes first.
            Core.run(context, { core -> core.startEngine(Router, Router) }) { result ->
                result.onFailure { Diag.log("Engine ishga tushmadi: ${it.javaClass.simpleName}") }
            }
        }
    }

    /** Called on the main thread when a surface goes. The engine stops with the last one. */
    fun detach(context: Context, surface: Surface) {
        surfaces.remove(surface)
        if (current === surface) {
            current = surfaces.lastOrNull()
            busy = false
        }
        if (surfaces.isEmpty() && started) {
            started = false
            // Off the main thread: the engine may be waiting on it to finish an insertion.
            Core.run(context, { it.stopEngine() }) {}
        }
    }

    /**
     * The next dictation is `surface`'s. False while another surface's dictation is under way: that
     * one finishes where it started.
     */
    fun claim(surface: Surface): Boolean {
        val now = current
        if (busy && now != null && now !== surface) return false
        current = surface
        return true
    }

    fun owns(surface: Surface): Boolean = current === surface

    /** Runs `work` on the main thread and waits for it. Never called from the main thread. */
    fun <T> onMain(fallback: T, work: () -> T): T {
        if (Looper.myLooper() == Looper.getMainLooper()) return work()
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

    /** What the engine holds: every call goes to the surface whose dictation it is. */
    private object Router : Screen, Microphone {
        override fun captureTarget(): FieldTarget? = current?.captureTarget()

        override fun insert(target: FieldTarget?, text: String): InsertResult = current?.insert(target, text) ?: InsertResult.Failed

        override fun copy(text: String): Boolean = current?.copy(text) ?: false

        override fun undo(target: FieldTarget): Boolean = current?.undo(target) ?: false

        override fun show(state: BubbleState) {
            busy = state is BubbleState.Listening || state is BubbleState.Processing
            current?.show(state)
        }

        override fun level(level: Float) {
            current?.level(level)
        }

        override fun live(text: String) {
            current?.live(text)
        }

        override fun cue(start: Boolean) {
            current?.cue(start)
        }

        override fun openApp(reason: String) {
            current?.openApp(reason)
        }

        override fun readField(target: FieldTarget): String? = current?.readField(target)

        override fun open() {
            current?.open()
        }

        override fun close() {
            current?.close()
        }
    }
}
