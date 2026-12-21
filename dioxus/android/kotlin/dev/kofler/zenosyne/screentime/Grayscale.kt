package dev.kofler.zenosyne.screentime

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.provider.Settings
import dev.kofler.zenosyne.AppLog

/**
 * Grays the screen while chosen apps are open, using Android's color
 * correction set to monochrome. Changing it needs `WRITE_SECURE_SETTINGS`,
 * which only adb or Shizuku can grant; the user's own color correction is
 * put back afterwards.
 */
internal object Grayscale {
    private const val ENABLED = "accessibility_display_daltonizer_enabled"
    private const val MODE = "accessibility_display_daltonizer"
    private const val MONOCHROME = 0

    fun allowed(context: Context): Boolean =
        context.checkSelfPermission(Manifest.permission.WRITE_SECURE_SETTINGS) == PackageManager.PERMISSION_GRANTED

    /** Turns grayscale on or off, remembering what it was before. */
    fun set(context: Context, on: Boolean) {
        if (!allowed(context)) return
        val resolver = context.contentResolver
        try {
            if (on) {
                Store.edit { state ->
                    if (state.grayscaleSaved == null) {
                        state.grayscaleSaved = intArrayOf(
                            Settings.Secure.getInt(resolver, ENABLED, 0),
                            Settings.Secure.getInt(resolver, MODE, -1),
                        )
                    }
                }
                Settings.Secure.putInt(resolver, MODE, MONOCHROME)
                Settings.Secure.putInt(resolver, ENABLED, 1)
            } else {
                val saved = Store.edit { state -> state.grayscaleSaved.also { state.grayscaleSaved = null } } ?: return
                if (saved[1] >= 0) Settings.Secure.putInt(resolver, MODE, saved[1])
                Settings.Secure.putInt(resolver, ENABLED, saved[0])
            }
        } catch (error: SecurityException) {
            AppLog.w(context, "ZenosyneScreenTime", "Could not change grayscale", error)
        }
    }
}
