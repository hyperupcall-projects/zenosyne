package dev.kofler.zenosyne.fitness

import android.bluetooth.BluetoothManager
import android.content.Context
import android.content.pm.PackageManager
import android.hardware.Sensor
import android.hardware.SensorManager
import android.location.LocationManager
import android.os.Build
import android.app.NotificationManager
import android.os.PowerManager
import org.json.JSONObject

/** What the person lets the Fitness Tracker use. */
internal object Access {
    const val FINE = "android.permission.ACCESS_FINE_LOCATION"
    const val COARSE = "android.permission.ACCESS_COARSE_LOCATION"
    const val BACKGROUND = "android.permission.ACCESS_BACKGROUND_LOCATION"
    const val ACTIVITY = "android.permission.ACTIVITY_RECOGNITION"
    const val SCAN = "android.permission.BLUETOOTH_SCAN"
    const val CONNECT = "android.permission.BLUETOOTH_CONNECT"
    const val NOTIFY = "android.permission.POST_NOTIFICATIONS"

    fun has(context: Context, permission: String) =
        context.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED

    fun location(context: Context) = has(context, FINE)
    fun steps(context: Context) = Build.VERSION.SDK_INT < 29 || has(context, ACTIVITY)
    fun background(context: Context) = location(context) && (Build.VERSION.SDK_INT < 29 || has(context, BACKGROUND))
    /** Before Android 12, looking for sensors counted as looking for the position. */
    fun bluetooth(context: Context) =
        if (Build.VERSION.SDK_INT >= 31) has(context, SCAN) && has(context, CONNECT) else location(context)

    /** The permissions something needs. */
    fun needed(what: String): Array<String> = when (what) {
        "location" -> arrayOf(FINE, COARSE) + (if (Build.VERSION.SDK_INT >= 33) arrayOf(NOTIFY) else emptyArray()) +
            (if (Build.VERSION.SDK_INT >= 29) arrayOf(ACTIVITY) else emptyArray())
        "steps" -> (if (Build.VERSION.SDK_INT >= 29) arrayOf(ACTIVITY) else emptyArray()) +
            (if (Build.VERSION.SDK_INT >= 33) arrayOf(NOTIFY) else emptyArray())
        "background" -> if (Build.VERSION.SDK_INT >= 29) arrayOf(BACKGROUND) else arrayOf(FINE, COARSE)
        "bluetooth" -> if (Build.VERSION.SDK_INT >= 31) arrayOf(SCAN, CONNECT) else arrayOf(FINE, COARSE)
        else -> emptyArray()
    }

    fun granted(context: Context, what: String) = when (what) {
        "location" -> location(context)
        "steps" -> steps(context)
        "background" -> background(context)
        "bluetooth" -> bluetooth(context)
        else -> false
    }

    fun status(context: Context): JSONObject = JSONObject()
        .put("location", location(context))
        .put("steps", steps(context))
        .put("background", background(context))
        .put("bluetooth", bluetooth(context))
        .put("notifications", context.getSystemService(NotificationManager::class.java).areNotificationsEnabled())
        .put("gps_on", runCatching {
            context.getSystemService(LocationManager::class.java).isProviderEnabled(LocationManager.GPS_PROVIDER)
        }.getOrDefault(false))
        .put("bluetooth_on", runCatching {
            context.getSystemService(BluetoothManager::class.java)?.adapter?.isEnabled == true
        }.getOrDefault(false))
        .put("has_steps", context.getSystemService(SensorManager::class.java).getDefaultSensor(Sensor.TYPE_STEP_COUNTER) != null)
        .put("has_bluetooth", context.packageManager.hasSystemFeature(PackageManager.FEATURE_BLUETOOTH_LE))
        .put("unrestricted", context.getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(context.packageName))
}
