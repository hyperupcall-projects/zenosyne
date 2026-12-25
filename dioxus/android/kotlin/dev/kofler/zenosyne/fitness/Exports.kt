package dev.kofler.zenosyne.fitness

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import android.util.Base64
import dev.kofler.zenosyne.widget.WidgetRefreshService
import org.json.JSONObject
import java.io.File

/** The automatic copies of workouts, which are made in the widget's process so that they need no app. */
internal object Exports {
    fun soon(context: Context) = WidgetRefreshService.export(context, later = false)

    /** Whether there is anywhere to copy to. */
    fun sync(context: Context, wanted: Boolean) =
        if (wanted) WidgetRefreshService.export(context, later = true) else WidgetRefreshService.stopExports(context)

    /** Writes a file to a folder the person chose. Its bytes come in a file of the app's own. */
    fun write(context: Context, request: JSONObject) {
        val tree = Uri.parse(request.getString("folder"))
        val folder = DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))
        val file = try {
            DocumentsContract.createDocument(context.contentResolver, folder, request.getString("mime"), request.getString("name"))
        } catch (error: Exception) {
            throw IllegalStateException("The folder is gone, or Zenosyne may no longer use it. Choose it again.", error)
        } ?: error("The folder took no file.")
        context.contentResolver.openOutputStream(file, "w")!!.use { out ->
            File(request.getString("path")).inputStream().use { it.copyTo(out) }
        }
    }

    fun encode(bytes: ByteArray): String = Base64.encodeToString(bytes, Base64.NO_WRAP)
}
