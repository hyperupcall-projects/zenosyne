package dev.kofler.zenosyne.fitness

import android.app.Application
import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import dev.kofler.zenosyne.AppLog
import org.json.JSONArray
import org.json.JSONObject
import org.mapsforge.core.model.Tile
import org.mapsforge.map.android.graphics.AndroidGraphicFactory
import org.mapsforge.map.android.rendertheme.ContentRenderTheme
import org.mapsforge.map.datastore.MultiMapDataStore
import org.mapsforge.map.layer.labels.MapDataStoreLabelStore
import org.mapsforge.map.layer.renderer.DatabaseRenderer
import org.mapsforge.map.layer.renderer.RendererJob
import org.mapsforge.map.model.DisplayModel
import org.mapsforge.map.reader.MapFile
import org.mapsforge.map.rendertheme.XmlRenderTheme
import org.mapsforge.map.rendertheme.ZipRenderTheme
import org.mapsforge.map.rendertheme.ZipXmlThemeResourceProvider
import org.mapsforge.map.rendertheme.internal.MapsforgeThemes
import org.mapsforge.map.rendertheme.rule.RenderThemeFuture
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileInputStream
import java.util.zip.ZipInputStream

/**
 * Draws tiles from the map files (`.map`) in a folder the person chose, with
 * mapsforge. A theme (`.xml`, or a `.zip` of one) in it is used for how they
 * look. Nothing is asked of any server.
 */
internal object OfflineMaps {
    private const val TILE = 512
    private var opened: Maps? = null

    private class Maps(val folder: String, val renderer: DatabaseRenderer, val data: MultiMapDataStore,
        val theme: RenderThemeFuture, val display: DisplayModel, val names: List<String>)

    /** The picture of a tile, or nothing where no file has a map. */
    @Synchronized fun tile(context: Context, request: JSONObject): JSONObject {
        val maps = open(context, request.getString("folder"))
        val tile = Tile(request.getInt("x"), request.getInt("y"), request.getInt("z").toByte(), TILE)
        if (maps.names.isEmpty() || !maps.data.supportsTile(tile)) return JSONObject()
        val picture = maps.renderer.executeJob(RendererJob(tile, maps.data, maps.theme, maps.display, 1f, false, false))
            ?: error("The map could not be drawn.")
        val png = ByteArrayOutputStream().also(picture::compress).toByteArray()
        picture.decrementRefCount()
        return JSONObject().put("png", Exports.encode(png))
    }

    /** Reads the folder anew, and says which maps are in it. */
    @Synchronized fun look(context: Context, folder: String): JSONObject {
        opened?.data?.close()
        opened = null
        return JSONObject().put("maps", JSONArray(if (folder.isEmpty()) emptyList<String>() else open(context, folder).names))
    }

    private fun open(context: Context, folder: String): Maps {
        opened?.takeIf { it.folder == folder }?.let { return it }
        AndroidGraphicFactory.createInstance(context.applicationContext as Application)
        AndroidGraphicFactory.INSTANCE.setSvgCacheDir(File(context.cacheDir, "fitness-map-symbols").apply { mkdirs() })
        val data = MultiMapDataStore(MultiMapDataStore.DataPolicy.RETURN_ALL)
        val names = mutableListOf<String>()
        var look: XmlRenderTheme? = null
        for ((name, uri) in files(context, folder)) try {
            when {
                name.endsWith(".map", true) -> {
                    val file = context.contentResolver.openInputStream(uri) as? FileInputStream ?: continue
                    data.addMapDataStore(MapFile(file, 0, null), true, true)
                    names.add(name)
                }
                look == null && name.endsWith(".xml", true) -> look = ContentRenderTheme(context.contentResolver, uri)
                look == null && name.endsWith(".zip", true) -> look = zipped(context, uri)
            }
        } catch (error: Exception) {
            AppLog.w(context, Engine.TAG, "Skipping a file of the map folder", error)
        }
        val display = DisplayModel().apply {
            setFixedTileSize(TILE)
            // A tile is shown at half its size, whatever the screen's density is.
            setUserScaleFactor(2f / DisplayModel.getDeviceScaleFactor())
        }
        val theme = RenderThemeFuture(AndroidGraphicFactory.INSTANCE, look ?: MapsforgeThemes.DEFAULT, display)
        Thread(theme).start()
        val labels = MapDataStoreLabelStore(data, theme, 1f, display, AndroidGraphicFactory.INSTANCE)
        val renderer = DatabaseRenderer(data, AndroidGraphicFactory.INSTANCE, null, labels, true, false, null)
        return Maps(folder, renderer, data, theme, display, names).also { opened = it }
    }

    private fun zipped(context: Context, uri: Uri): XmlRenderTheme? {
        fun zip() = ZipInputStream(context.contentResolver.openInputStream(uri)!!.buffered())
        val name = ZipXmlThemeResourceProvider.scanXmlThemes(zip()).firstOrNull() ?: return null
        return ZipRenderTheme(name, ZipXmlThemeResourceProvider(zip()))
    }

    private fun files(context: Context, folder: String): List<Pair<String, Uri>> {
        val tree = Uri.parse(folder)
        val children = DocumentsContract.buildChildDocumentsUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))
        val columns = arrayOf(DocumentsContract.Document.COLUMN_DISPLAY_NAME, DocumentsContract.Document.COLUMN_DOCUMENT_ID)
        val found = mutableListOf<Pair<String, Uri>>()
        context.contentResolver.query(children, columns, null, null, null)?.use {
            while (it.moveToNext()) found.add(it.getString(0) to DocumentsContract.buildDocumentUriUsingTree(tree, it.getString(1)))
        }
        return found.sortedBy { it.first }
    }
}
