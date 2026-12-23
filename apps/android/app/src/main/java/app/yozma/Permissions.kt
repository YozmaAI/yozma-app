package app.yozma

import android.Manifest
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.provider.Settings
import android.view.inputmethod.InputMethodManager
import app.yozma.keyboard.YozmaKeyboard

/** What Yozma needs from Android, how to tell whether it has it, and where to send the person for it. */
object Permissions {
    fun microphone(context: Context) =
        context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED

    fun overlay(context: Context) = Settings.canDrawOverlays(context)

    fun accessibility(context: Context): Boolean {
        val enabled = Settings.Secure.getString(context.contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES).orEmpty()
        val mine = ComponentName(context, YozmaAccessibilityService::class.java)
        // Phones write the name long ("app.yozma/app.yozma.X") or short ("app.yozma/.X"): compare
        // the components, not the text. A Redmi Note 14 stayed on this step with the switch on.
        return enabled.split(':').any { ComponentName.unflattenFromString(it.trim()) == mine }
    }

    /** Yozma's keyboard is switched on in Android's list of keyboards. */
    fun keyboardEnabled(context: Context): Boolean {
        val mine = ComponentName(context, YozmaKeyboard::class.java)
        val keyboards = context.getSystemService(InputMethodManager::class.java)?.enabledInputMethodList.orEmpty()
        return keyboards.any { it.component == mine }
    }

    /** Yozma's keyboard is the one that comes up when a field is tapped. */
    fun keyboardChosen(context: Context): Boolean {
        val current = Settings.Secure.getString(context.contentResolver, Settings.Secure.DEFAULT_INPUT_METHOD) ?: return false
        return ComponentName.unflattenFromString(current) == ComponentName(context, YozmaKeyboard::class.java)
    }

    /** Android's list of keyboards, where Yozma's is switched on. */
    fun keyboardSettings() = Intent(Settings.ACTION_INPUT_METHOD_SETTINGS)

    /** Switched on, yet Android has not started it: on Xiaomi phones Autostart is usually off. */
    fun accessibilityStuck(context: Context) = accessibility(context) && YozmaAccessibilityService.instance == null

    fun isXiaomi() = Build.MANUFACTURER.lowercase() in setOf("xiaomi", "redmi", "poco")

    /**
     * Xiaomi's Autostart list. Without Autostart, MIUI and HyperOS refuse to start the app for its
     * accessibility service, and Settings then says the service is not working.
     */
    fun autostartSettings(context: Context): Intent =
        if (isXiaomi()) {
            Intent().setComponent(ComponentName("com.miui.securitycenter", "com.miui.permcenter.autostart.AutoStartManagementActivity"))
        } else {
            appDetails(context)
        }

    fun notifications(context: Context) = Build.VERSION.SDK_INT < 33 ||
        context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED

    fun battery(context: Context) =
        context.getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(context.packageName)

    /**
     * Microphone, overlay and accessibility: without any of them the floating button cannot work
     * at all. The keyboard needs only the microphone.
     */
    fun essentials(context: Context) = microphone(context) && overlay(context) && accessibility(context)

    fun overlaySettings(context: Context) =
        Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:${context.packageName}"))

    /** Android's page where an app may be let to ring exactly on time (Android 12 and later). */
    fun exactAlarmSettings(context: Context) =
        Intent("android.settings.REQUEST_SCHEDULE_EXACT_ALARM", Uri.parse("package:${context.packageName}"))

    fun accessibilitySettings() = Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS)

    /** Where "Allow restricted settings" hides, behind the ⋮ menu. */
    fun appDetails(context: Context) =
        Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:${context.packageName}"))

    fun batterySettings(context: Context) =
        Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:${context.packageName}"))

    /** Brands that end background apps by their own rules, with what the person must change there. */
    fun brandAdvice(): String? = when (Build.MANUFACTURER.lowercase()) {
        "xiaomi", "redmi", "poco" -> app.yozma.ui.t("brand.xiaomi")
        "samsung" -> app.yozma.ui.t("brand.samsung")
        "tecno", "infinix", "itel" -> app.yozma.ui.t("brand.transsion")
        "honor", "huawei" -> app.yozma.ui.t("brand.honor")
        else -> null
    }
}
