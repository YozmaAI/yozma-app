package app.yozma

import android.annotation.SuppressLint
import android.app.PendingIntent
import android.content.Intent
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import app.yozma.ui.I18n
import app.yozma.ui.t

/** The Yozma button on or off from the Quick Settings shade, without opening the app. */
class YozmaTileService : TileService() {
    override fun onStartListening() {
        I18n.init(this)
        refresh(BubbleService.instance != null)
    }

    override fun onClick() {
        if (BubbleService.instance != null) {
            startService(Intent(this, BubbleService::class.java).setAction(BubbleService.ACTION_STOP))
            refresh(false)
            return
        }
        if (!Permissions.essentials(this)) {
            openApp()
            return
        }
        try {
            startForegroundService(Intent(this, BubbleService::class.java))
            refresh(true)
        } catch (e: Exception) {
            // Some versions refuse a foreground service from here; the app can always start it.
            Diag.log("Tile xizmatni yoqa olmadi: ${e.javaClass.simpleName}")
            openApp()
        }
    }

    private fun refresh(on: Boolean) {
        val tile = qsTile ?: return
        tile.state = if (on) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
        tile.label = t("tile.label")
        tile.updateTile()
    }

    @SuppressLint("StartActivityAndCollapseDeprecated")
    private fun openApp() {
        val intent = Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (Build.VERSION.SDK_INT >= 34) {
            startActivityAndCollapse(PendingIntent.getActivity(this, 0, intent, PendingIntent.FLAG_IMMUTABLE))
        } else {
            @Suppress("DEPRECATION")
            startActivityAndCollapse(intent)
        }
    }
}
