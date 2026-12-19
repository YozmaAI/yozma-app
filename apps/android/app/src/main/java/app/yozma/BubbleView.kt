package app.yozma

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import android.os.SystemClock
import android.text.TextPaint
import android.text.TextUtils
import android.util.TypedValue
import android.view.View
import kotlin.math.sin

/**
 * The floating button, in the desktop Bar's colours: dark green with cream.
 * Idle it is a small square; listening it widens into a pill with a cross, the live voice and a
 * check mark; while the text is on its way the bars ripple; a short message takes its place when
 * there is something to say or undo.
 */
@SuppressLint("ViewConstructor")
class BubbleView(context: Context) : View(context) {
    sealed class Look {
        data object Idle : Look()
        data object Listening : Look()
        data object Processing : Look()
        data class Message(val text: String) : Look()
    }

    enum class Zone { CANCEL, FINISH }

    var look: Look = Look.Idle
        set(value) {
            field = value
            levels.fill(0f)
            live = ""
            invalidate()
        }

    /** The words heard so far while listening, on a plan with live text. Empty shows the voice bars. */
    var live: String = ""
        set(value) {
            field = value
            invalidate()
        }

    private val density = resources.displayMetrics.density
    private val background = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = GREEN }
    private val cream = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = CREAM }
    private val stroke = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = CREAM
        style = Paint.Style.STROKE
        strokeWidth = 2 * density
        strokeCap = Paint.Cap.ROUND
    }
    private val circle = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0x33FDFBF7 }
    private val label = TextPaint(Paint.ANTI_ALIAS_FLAG).apply {
        color = CREAM
        textSize = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, 13f, resources.displayMetrics)
    }
    private val shape = RectF()
    private val levels = FloatArray(BARS)

    fun widthPx(): Int = when (val current = look) {
        Look.Idle -> (IDLE_DP * density).toInt()
        Look.Listening -> ((if (live.isEmpty()) LISTENING_DP else LIVE_DP) * density).toInt()
        Look.Processing -> (PROCESSING_DP * density).toInt()
        is Look.Message -> {
            val padding = 2 * 16 * density
            (label.measureText(current.text) + padding).coerceIn(PROCESSING_DP * density, MESSAGE_MAX_DP * density).toInt()
        }
    }

    fun heightPx(): Int = (HEIGHT_DP * density).toInt()

    /** Which button a tap at `x` meant while listening: the cross on the left, anything else finishes. */
    fun zone(x: Float): Zone = if (x < height) Zone.CANCEL else Zone.FINISH

    /** 0..1, about ten times a second while listening. Any thread. */
    fun pushLevel(level: Float) {
        post {
            System.arraycopy(levels, 1, levels, 0, levels.size - 1)
            levels[levels.size - 1] = level
            invalidate()
        }
    }

    override fun onDraw(canvas: Canvas) {
        val w = width.toFloat()
        val h = height.toFloat()
        shape.set(0f, 0f, w, h)
        val radius = if (look == Look.Idle) 14 * density else h / 2
        canvas.drawRoundRect(shape, radius, radius, background)

        when (val current = look) {
            Look.Idle -> drawLogo(canvas, w, h)
            Look.Listening -> {
                // The cross, in a faint circle on the left.
                val c = h / 2
                canvas.drawCircle(c, c, c - 6 * density, circle)
                val arm = 5 * density
                canvas.drawLine(c - arm, c - arm, c + arm, c + arm, stroke)
                canvas.drawLine(c - arm, c + arm, c + arm, c - arm, stroke)
                // The check mark, in a cream circle on the right.
                val r = w - c
                canvas.drawCircle(r, c, c - 6 * density, cream)
                val tick = Paint(stroke).apply { color = GREEN }
                canvas.drawLine(r - 6 * density, c, r - 2 * density, c + 4 * density, tick)
                canvas.drawLine(r - 2 * density, c + 4 * density, r + 6 * density, c - 5 * density, tick)
                if (live.isEmpty()) {
                    val heights = FloatArray(levels.size) { 0.12f + 0.88f * levels[it] }
                    drawBars(canvas, heights, h, w - h, h, 0.38f)
                } else {
                    // The newest words, between the cross and the check mark; older ones give way.
                    val from = h + 4 * density
                    val room = w - h - 4 * density - from
                    val text = TextUtils.ellipsize(live, label, room, TextUtils.TruncateAt.START).toString()
                    val y = h / 2 - (label.descent() + label.ascent()) / 2
                    canvas.drawText(text, from, y, label)
                }
            }
            Look.Processing -> {
                val t = SystemClock.uptimeMillis() / 160.0
                val heights = FloatArray(7) { (0.35 + 0.3 * sin(t + it * 0.9)).toFloat() }
                drawBars(canvas, heights, 0f, w, h, 0.42f)
                postInvalidateOnAnimation()
            }
            is Look.Message -> {
                val room = w - 2 * 16 * density
                val text = TextUtils.ellipsize(current.text, label, room, TextUtils.TruncateAt.END).toString()
                val y = h / 2 - (label.descent() + label.ascent()) / 2
                canvas.drawText(text, (w - label.measureText(text)) / 2, y, label)
            }
        }
    }

    /**
     * Yozma's mark, the five rounded bars of the app icon that make a Y, in paper on green. The
     * numbers are the icon's own (a 512 px icon, measured around the mark's centre).
     */
    private fun drawLogo(canvas: Canvas, w: Float, h: Float) {
        val scale = h * 0.56f / LOGO_HEIGHT
        val half = LOGO_BAR / 2 * scale
        for (bar in LOGO_BARS) {
            val x = w / 2 + bar[0] * scale
            shape.set(x - half, h / 2 + bar[1] * scale, x + half, h / 2 + bar[2] * scale)
            canvas.drawRoundRect(shape, half, half, cream)
        }
    }

    /** Bars centred between `from` and `to`. */
    private fun drawBars(canvas: Canvas, heights: FloatArray, from: Float, to: Float, h: Float, scale: Float) {
        val barWidth = 3 * density
        val gap = 3 * density
        val total = heights.size * barWidth + (heights.size - 1) * gap
        var x = from + (to - from - total) / 2
        for (part in heights) {
            val half = part * h * scale
            shape.set(x, h / 2 - half, x + barWidth, h / 2 + half)
            canvas.drawRoundRect(shape, barWidth / 2, barWidth / 2, cream)
            x += barWidth + gap
        }
    }

    companion object {
        /** The mark: each bar's centre from the middle, its top and its bottom, in icon pixels. */
        private val LOGO_BARS = arrayOf(
            floatArrayOf(-105f, -127.5f, -37.5f),
            floatArrayOf(-52f, -85.5f, 14.5f),
            floatArrayOf(0f, -23.5f, 127.5f),
            floatArrayOf(52f, -85.5f, 14.5f),
            floatArrayOf(104f, -127.5f, -37.5f),
        )
        private const val LOGO_HEIGHT = 255f
        private const val LOGO_BAR = 32f
        const val GREEN = 0xFF153A2A.toInt()
        const val CREAM = 0xFFFDFBF7.toInt()
        const val IDLE_DP = 48
        const val LISTENING_DP = 176
        const val LIVE_DP = 280
        const val PROCESSING_DP = 96
        const val MESSAGE_MAX_DP = 280
        const val HEIGHT_DP = 48
        private const val BARS = 11
    }
}
