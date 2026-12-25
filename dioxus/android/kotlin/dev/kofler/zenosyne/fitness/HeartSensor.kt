package dev.kofler.zenosyne.fitness

import android.annotation.SuppressLint
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothGatt
import android.bluetooth.BluetoothGattCallback
import android.bluetooth.BluetoothGattCharacteristic
import android.bluetooth.BluetoothGattDescriptor
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothProfile
import android.bluetooth.le.ScanCallback
import android.bluetooth.le.ScanFilter
import android.bluetooth.le.ScanResult
import android.bluetooth.le.ScanSettings
import android.content.Context
import android.os.Handler
import android.os.Looper
import android.os.ParcelUuid
import dev.kofler.zenosyne.AppLog
import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID

private fun assigned(number: String) = UUID.fromString("0000$number-0000-1000-8000-00805f9b34fb")
private val SERVICE = assigned("180d")
private val MEASUREMENT = assigned("2a37")
private val NOTIFY = assigned("2902")

/** A Bluetooth chest strap or watch that tells the heart rate. It is looked for again whenever it goes out of reach. */
@SuppressLint("MissingPermission") // The callers check it.
internal class HeartSensor(
    private val context: Context,
    private val onState: (String) -> Unit,
    private val onBeat: (Int) -> Unit,
) {
    private var gatt: BluetoothGatt? = null
    var address = ""
        private set

    fun connect(to: String) {
        if (to == address && gatt != null) return
        close()
        address = to
        if (to.isEmpty()) return
        try {
            val device = context.getSystemService(BluetoothManager::class.java)?.adapter
                ?.takeIf { it.isEnabled }?.getRemoteDevice(to) ?: return
            onState("connecting")
            gatt = device.connectGatt(context, true, callback, BluetoothDevice.TRANSPORT_LE)
        } catch (error: Exception) {
            AppLog.w(context, Engine.TAG, "Could not reach the heart rate sensor", error)
            onState("none")
        }
    }

    fun close() {
        if (gatt != null) onState("none")
        runCatching { gatt?.disconnect(); gatt?.close() }
        gatt = null
        address = ""
    }

    private val callback = object : BluetoothGattCallback() {
        override fun onConnectionStateChange(gatt: BluetoothGatt, status: Int, state: Int) {
            if (gatt !== this@HeartSensor.gatt) return
            if (state == BluetoothProfile.STATE_CONNECTED) gatt.discoverServices()
            else if (state == BluetoothProfile.STATE_DISCONNECTED) onState("away")
        }

        override fun onServicesDiscovered(gatt: BluetoothGatt, status: Int) {
            val measurement = gatt.getService(SERVICE)?.getCharacteristic(MEASUREMENT) ?: return onState("none")
            gatt.setCharacteristicNotification(measurement, true)
            val descriptor = measurement.getDescriptor(NOTIFY) ?: return
            @Suppress("DEPRECATION")
            descriptor.value = BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE
            @Suppress("DEPRECATION")
            gatt.writeDescriptor(descriptor)
            onState("connected")
        }

        @Deprecated("Android 12 and older call it, and so do newer ones")
        override fun onCharacteristicChanged(gatt: BluetoothGatt, characteristic: BluetoothGattCharacteristic) {
            @Suppress("DEPRECATION")
            HeartRate.of(characteristic.value ?: return)?.let(onBeat)
        }
    }
}

/** What a sensor sends, as Bluetooth's Heart Rate Service has it. */
internal object HeartRate {
    fun of(value: ByteArray): Int? {
        fun byte(index: Int) = value.getOrNull(index)?.let { it.toInt() and 0xff }
        val long = (byte(0) ?: return null) and 1 != 0
        return if (long) (byte(1) ?: return null) or ((byte(2) ?: return null) shl 8) else byte(1)
    }
}

/** Looks for heart rate sensors nearby while the page asks for them. */
@SuppressLint("MissingPermission")
internal object HeartScan {
    private val found = linkedMapOf<String, String>()
    private val handler = Handler(Looper.getMainLooper())
    private var running: ScanCallback? = null
    private var failure = ""

    @Synchronized fun start(context: Context) {
        stop(context)
        found.clear()
        failure = ""
        val scanner = context.getSystemService(BluetoothManager::class.java)?.adapter?.bluetoothLeScanner
            ?: error("Turn on Bluetooth to look for sensors.")
        val callback = object : ScanCallback() {
            override fun onScanResult(type: Int, result: ScanResult) = synchronized(HeartScan) {
                val name = result.scanRecord?.deviceName ?: result.device.name
                if (name != null || result.device.address !in found) found[result.device.address] = name ?: "Heart rate sensor"
            }
            override fun onScanFailed(code: Int) = synchronized(HeartScan) { failure = "The search failed (error $code)." }
        }
        scanner.startScan(
            listOf(ScanFilter.Builder().setServiceUuid(ParcelUuid(SERVICE)).build()),
            ScanSettings.Builder().setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY).build(), callback,
        )
        running = callback
        handler.postDelayed({ if (running === callback) stop(context) }, 30_000)
    }

    @Synchronized fun stop(context: Context) {
        val callback = running ?: return
        running = null
        runCatching { context.getSystemService(BluetoothManager::class.java)?.adapter?.bluetoothLeScanner?.stopScan(callback) }
    }

    @Synchronized fun state(): JSONObject = JSONObject().put("scanning", running != null).put("failure", failure)
        .put("found", JSONArray(found.map { (address, name) -> JSONObject().put("address", address).put("name", name) }))
}
