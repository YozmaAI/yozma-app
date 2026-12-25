package app.yozma

import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import app.yozma.core.ReminderItem
import app.yozma.ui.I18n
import app.yozma.ui.t

/**
 * A note's reminder on the phone. One alarm waits for the earliest reminder. When it rings, the
 * phone restarts or the app opens, the core says what is due: each shows as a notification, and
 * the alarm is set for the next. The core keeps what was shown, so each shows once, and moves a
 * repeating one on to its next time.
 *
 * The alarm is exact where Android lets the app have exact alarms, and otherwise Android may ring
 * it a little late to save the battery.
 */
object Reminders {
    private const val CHANNEL = "reminders"
    private const val ACTION_RING = "app.yozma.REMINDER"
    /** A tap on a reminder opens its note. */
    const val EXTRA_NOTE = "app.yozma.note"
    /** Away from the button's own notification and from each other. */
    private const val FIRST_ID = 10_000

    /** Shows what is due and sets the alarm for the next one; `done` runs after, on the main thread. */
    fun check(context: Context, opening: Boolean, done: () -> Unit = {}) {
        val app = context.applicationContext
        Core.run(app, { core -> core.dueReminders(opening) to core.nextReminderAt() }) { result ->
            result.onSuccess { (due, next) ->
                due.forEach { show(app, it) }
                schedule(app, next)
            }.onFailure { Diag.log("Eslatmalar o'qilmadi: ${it.javaClass.simpleName}") }
            done()
        }
    }

    /** Whether a reminder rings to the minute. Since Android 14 that waits for the person's word. */
    fun exact(context: Context): Boolean =
        Build.VERSION.SDK_INT < 31 || context.getSystemService(AlarmManager::class.java)?.canScheduleExactAlarms() == true

    private fun show(context: Context, item: ReminderItem) {
        if (!Permissions.notifications(context)) return
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        manager.createNotificationChannel(NotificationChannel(CHANNEL, t("remind.channel"), NotificationManager.IMPORTANCE_HIGH))
        val open = Intent(context, MainActivity::class.java)
            .putExtra(EXTRA_NOTE, item.noteId)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        val id = FIRST_ID + (item.noteId % 100_000).toInt()
        val tap = PendingIntent.getActivity(context, id, open, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        val title = when {
            item.missed > 0u -> t("remind.missedMany", item.missed.toString())
            item.late -> t("remind.missed")
            else -> t("remind.title")
        }
        val notification = Notification.Builder(context, CHANNEL)
            .setSmallIcon(android.R.drawable.ic_popup_reminder)
            .setContentTitle(title)
            .setContentText(item.line)
            .setStyle(Notification.BigTextStyle().bigText(item.line))
            .setCategory(Notification.CATEGORY_REMINDER)
            .setContentIntent(tap)
            .setAutoCancel(true)
            .build()
        try {
            manager.notify(id, notification)
        } catch (e: SecurityException) {
            Diag.log("Eslatma ko'rsatilmadi: ${e.javaClass.simpleName}")
        }
    }

    private fun schedule(context: Context, at: Long?) {
        val alarms = context.getSystemService(AlarmManager::class.java) ?: return
        val ring = PendingIntent.getBroadcast(
            context, 0, Intent(context, ReminderReceiver::class.java).setAction(ACTION_RING),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        if (at == null) {
            alarms.cancel(ring)
            return
        }
        val exact = exact(context)
        try {
            if (exact) alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, ring)
            else alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, ring)
        } catch (e: SecurityException) {
            // Exact alarms were taken back meanwhile: a little late is still a reminder.
            alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, ring)
        }
    }

    fun isRing(intent: Intent) = intent.action == ACTION_RING
}

/** The alarm rang, or the phone restarted or the app was updated, which clears the alarm. */
class ReminderReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val ring = Reminders.isRing(intent)
        if (!ring && intent.action != Intent.ACTION_BOOT_COMPLETED && intent.action != Intent.ACTION_MY_PACKAGE_REPLACED) return
        I18n.init(context)
        val pending = goAsync()
        // After a restart, what came due meanwhile was missed: several of them come as one.
        Reminders.check(context, opening = !ring) { pending.finish() }
    }
}
