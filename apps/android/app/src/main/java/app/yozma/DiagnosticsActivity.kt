package app.yozma

import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.graphics.Typeface
import android.os.Build
import android.os.Bundle
import android.view.View
import android.widget.Button
import android.widget.CheckBox
import android.widget.LinearLayout
import android.widget.RadioButton
import android.widget.RadioGroup
import android.widget.ScrollView
import android.widget.TextView
import androidx.core.view.WindowCompat

/**
 * For testing on real phones: what is granted, the two microphone modes, and the log. Plain views
 * on purpose, so it keeps working whatever happens to the real screens.
 */
class DiagnosticsActivity : Activity() {
    private lateinit var prefs: Prefs
    private lateinit var status: TextView
    private lateinit var log: TextView

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        prefs = Prefs(this)
        val pad = dp(16)
        val column = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad, pad, pad)
        }
        column.addView(TextView(this).apply {
            text = "Yozma: jurnal"
            textSize = 22f
            setTypeface(typeface, Typeface.BOLD)
        })
        status = TextView(this).apply { setPadding(0, dp(12), 0, dp(8)) }
        column.addView(status)

        val modes = RadioGroup(this).apply { setPadding(0, dp(12), 0, 0) }
        val modeA = RadioButton(this).apply {
            id = View.generateViewId()
            text = "A: mikrofon turi doim yoqiq"
        }
        val modeB = RadioButton(this).apply {
            id = View.generateViewId()
            text = "B: mikrofon turi faqat bosilganda"
        }
        modes.addView(modeA)
        modes.addView(modeB)
        modes.check(if (prefs.modeB) modeB.id else modeA.id)
        modes.setOnCheckedChangeListener { _, checked ->
            prefs.modeB = checked == modeB.id
            if (BubbleService.instance != null) startForegroundService(Intent(this, BubbleService::class.java))
        }
        // The two ways of holding the microphone are compared on test builds only.
        val testing = applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0
        if (testing) column.addView(modes)

        if (testing) column.addView(CheckBox(this).apply {
            text = "Tugma har doim körinsin"
            isChecked = prefs.alwaysShow
            setOnCheckedChangeListener { _, checked ->
                prefs.alwaysShow = checked
                BubbleService.instance?.updateVisibility()
            }
        })

        column.addView(TextView(this).apply {
            text = "Jurnal"
            setTypeface(typeface, Typeface.BOLD)
            setPadding(0, dp(12), 0, 0)
        })
        log = TextView(this).apply {
            typeface = Typeface.MONOSPACE
            textSize = 11f
            setTextIsSelectable(true)
        }
        column.addView(log)
        column.addView(Button(this).apply {
            text = "Jurnalni nusxalaş"
            isAllCaps = false
            setOnClickListener {
                val clipboard = getSystemService(ClipboardManager::class.java)
                clipboard.setPrimaryClip(ClipData.newPlainText("Yozma jurnal", statusText() + "\n\n" + Diag.text()))
            }
        })
        // Android 15 draws a page under the clock and the bar at the bottom unless it asks for room.
        // The page is light, so the clock and the signs above it have to be dark.
        WindowCompat.getInsetsController(window, window.decorView).apply {
            isAppearanceLightStatusBars = true
            isAppearanceLightNavigationBars = true
        }
        setContentView(ScrollView(this).apply {
            fitsSystemWindows = true
            addView(column)
        })
    }

    override fun onResume() {
        super.onResume()
        Diag.listener = { log.text = Diag.text() }
        status.text = statusText()
        log.text = Diag.text()
    }

    override fun onPause() {
        Diag.listener = null
        super.onPause()
    }

    private fun statusText(): String {
        fun mark(ok: Boolean) = if (ok) "✓" else "✗"
        return listOf(
            "${Build.MANUFACTURER} ${Build.MODEL}, Android ${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT}), " +
                "usul ${if (prefs.modeB) "B" else "A"}, versiya ${BuildConfigVersion.name(this)}",
            "${mark(Permissions.microphone(this))} Mikrofon",
            "${mark(Permissions.overlay(this))} Ustida körsatiş",
            "${mark(Permissions.accessibility(this))} Accessibility",
            "${mark(Permissions.notifications(this))} Bildirishnoma",
            "${mark(Permissions.battery(this))} Batareya çeklovisiz",
            "${mark(BubbleService.instance != null)} Tugma xizmati",
        ).joinToString("\n")
    }

    private fun dp(value: Int) = (value * resources.displayMetrics.density).toInt()
}
