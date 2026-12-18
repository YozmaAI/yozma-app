package app.yozma

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/**
 * Brings the button back after the app is updated or the phone restarts, if the person had it on.
 * Both broadcasts may start a foreground service from the background; the microphone is asked
 * for later, on the first tap (BubbleService.EXTRA_UNSEEN).
 */
class Restart : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != Intent.ACTION_MY_PACKAGE_REPLACED && intent.action != Intent.ACTION_BOOT_COMPLETED) return
        if (!Prefs(context).wanted || !Permissions.essentials(context) || BubbleService.instance != null) return
        try {
            context.startForegroundService(Intent(context, BubbleService::class.java).putExtra(BubbleService.EXTRA_UNSEEN, true))
            Diag.log("Tugma qayta yoqildi: ${if (intent.action == Intent.ACTION_BOOT_COMPLETED) "telefon yoqildi" else "yangilandi"}")
        } catch (e: Exception) {
            // The app will offer to turn it on the next time it is opened.
            Diag.log("Tugma qayta yoqilmadi: ${e.javaClass.simpleName}")
        }
    }
}
