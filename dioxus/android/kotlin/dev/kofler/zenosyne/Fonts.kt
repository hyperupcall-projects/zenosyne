package dev.kofler.zenosyne

import android.content.Context
import android.graphics.Typeface
import android.os.Build
import java.io.File

/**
 * The app's typeface (Zenosyne Sans, the font the webview draws in) for what
 * Android draws itself. It is one variable font holding every weight, so each
 * weight is made from it by setting its `wght` axis.
 */
object Fonts {
    private val faces = HashMap<Int, Typeface>()

    /** The font at [weight], from 300 to 700. */
    @Synchronized
    fun sans(context: Context, weight: Int = 400): Typeface =
        faces.getOrPut(weight) { load(context.applicationContext, weight.coerceIn(300, 700)) }

    private fun load(context: Context, weight: Int): Typeface = try {
        val file = fontFile(context)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            Typeface.Builder(file)
                .setFontVariationSettings("'wght' $weight")
                .setWeight(weight)
                .build()
        } else {
            Typeface.createFromFile(file)
        }
    } catch (_: Exception) {
        Typeface.create(if (weight >= 500) "sans-serif-medium" else "sans-serif", Typeface.NORMAL)
    }

    /** The font as a file, which is what a weight can be set on, copied out of the app once. */
    private fun fontFile(context: Context): File {
        val file = File(context.noBackupFilesDir, "zenosyne-sans.ttf")
        val bytes = context.resources.openRawResource(R.font.zenosyne_sans).use { it.readBytes() }
        if (!file.exists() || file.length() != bytes.size.toLong()) {
            val partial = File(file.path + ".part")
            partial.writeBytes(bytes)
            partial.renameTo(file)
        }
        return file
    }
}
