package dev.kofler.zenosyne.food

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.ExifInterface
import com.google.android.gms.tasks.Tasks
import com.google.mlkit.vision.barcode.BarcodeScannerOptions
import com.google.mlkit.vision.barcode.BarcodeScanning
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.common.InputImage
import java.io.ByteArrayInputStream
import java.util.concurrent.TimeUnit
import org.json.JSONArray
import org.json.JSONObject

/**
 * Finds the barcodes and QR codes in a photo with ML Kit, on this device. Its
 * model is part of the app, so it works without Google Play services and
 * without a connection. Called from core/src/food/barcode.rs, never on the main
 * thread.
 */
object Barcodes {
    /** Longer sides only take more memory: ML Kit needs two pixels per bar. */
    private const val LONGEST = 2400

    @JvmStatic
    fun run(@Suppress("UNUSED_PARAMETER") context: Context, @Suppress("UNUSED_PARAMETER") input: String, photo: ByteArray): String = try {
        val options = BarcodeScannerOptions.Builder().setBarcodeFormats(
            Barcode.FORMAT_EAN_13,
            Barcode.FORMAT_EAN_8,
            Barcode.FORMAT_UPC_A,
            Barcode.FORMAT_UPC_E,
            Barcode.FORMAT_QR_CODE,
            Barcode.FORMAT_DATA_MATRIX,
        ).build()
        val picture = open(photo) ?: error("This picture could not be opened. Try another.")
        val found = BarcodeScanning.getClient(options).use { scanner ->
            val image = InputImage.fromBitmap(picture, turn(photo))
            Tasks.await(scanner.process(image), 30, TimeUnit.SECONDS)
        }
        picture.recycle()
        val codes = JSONArray()
        for (code in found) {
            val text = code.rawValue ?: continue
            val square = code.format == Barcode.FORMAT_QR_CODE || code.format == Barcode.FORMAT_DATA_MATRIX
            codes.put(JSONObject().put("square", square).put("text", text))
        }
        JSONObject().put("codes", codes).toString()
    } catch (error: Throwable) {
        val cause = error.cause ?: error
        JSONObject().put("error", cause.message ?: cause.javaClass.simpleName).toString()
    }

    private fun open(photo: ByteArray): Bitmap? {
        val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(photo, 0, photo.size, options)
        var longest = maxOf(options.outWidth, options.outHeight)
        var sample = 1
        while (longest > LONGEST) {
            sample *= 2
            longest /= 2
        }
        options.inJustDecodeBounds = false
        options.inSampleSize = sample
        return BitmapFactory.decodeByteArray(photo, 0, photo.size, options)
    }

    /** How far the camera says the picture has to be turned. */
    private fun turn(photo: ByteArray): Int = try {
        val exif = ExifInterface(ByteArrayInputStream(photo))
        when (exif.getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL)) {
            ExifInterface.ORIENTATION_ROTATE_90, ExifInterface.ORIENTATION_TRANSPOSE -> 90
            ExifInterface.ORIENTATION_ROTATE_180, ExifInterface.ORIENTATION_FLIP_VERTICAL -> 180
            ExifInterface.ORIENTATION_ROTATE_270, ExifInterface.ORIENTATION_TRANSVERSE -> 270
            else -> 0
        }
    } catch (_: java.io.IOException) {
        0
    }
}
