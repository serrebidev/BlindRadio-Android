package dev.serrebi.blindradio

import android.content.Context
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import org.json.JSONObject
import java.io.File
import java.io.IOException

/**
 * Favorites shared through a folder picked in Settings. The engine reads and writes plain files, and
 * a picked folder has none, so its files are copied to a private folder and ours is copied back.
 * Reading and writing the picked folder can be slow: off the main thread. Engine calls stay on it.
 */
class FavoritesSync(private val context: Context, private val changed: () -> Unit, private val failed: (String) -> Unit) {
    private val main = Handler(Looper.getMainLooper())
    private val library = File(context.filesDir, "library.json")
    private var running = false
    private var lastRun = 0L
    private var seen = 0L
    private var said = false

    /** Asked every few seconds while the screen shows. */
    fun tick(now: Long) {
        val folder = Engine.settings.optString("sync_dir").takeUnless { Engine.settings.isNull("sync_dir") || it.isEmpty() } ?: return
        if (running || (lastRun != 0L && now - lastRun < EVERY_MS && library.lastModified() == seen)) return
        running = true
        lastRun = now
        val tree = Uri.parse(folder)
        val copy = File(context.filesDir, "sync")
        background({ pull(tree, copy) }) {
            val merged = Engine.call("sync", copy.path) as JSONObject
            seen = library.lastModified()
            if (merged.getBoolean("news")) changed()
            background({ push(tree, File(copy, merged.getString("file"))) }) { finish(null) }
        }
    }

    private fun finish(error: String?) {
        running = false
        if (error != null && !said) failed(error)
        said = error != null
    }

    private fun background(work: () -> Unit, then: () -> Unit) {
        Thread {
            val error = try { work(); null } catch (e: Exception) { e.message ?: e.toString() }
            main.post {
                if (error != null) finish(error)
                else try { then() } catch (e: EngineError) { finish(e.message) }
            }
        }.start()
    }

    /** Our files in the picked folder: name to address. */
    private fun files(tree: Uri): Map<String, Uri> {
        val children = DocumentsContract.buildChildDocumentsUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))
        val out = HashMap<String, Uri>()
        val cols = arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME)
        val rows = context.contentResolver.query(children, cols, null, null, null) ?: throw IOException(context.getString(R.string.folder_not_found))
        rows.use { c ->
            while (c.moveToNext()) {
                val name = c.getString(1) ?: continue
                // The name becomes a path below: nothing but our own kind of name.
                if (NAME.matches(name)) out[name] = DocumentsContract.buildDocumentUriUsingTree(tree, c.getString(0))
            }
        }
        return out
    }

    private fun read(file: Uri): ByteArray =
        context.contentResolver.openInputStream(file)?.use { it.readBytes() } ?: throw IOException(context.getString(R.string.file_not_readable))

    private fun pull(tree: Uri, copy: File) {
        copy.mkdirs()
        val there = files(tree)
        copy.listFiles()?.filter { it.name !in there }?.forEach { it.delete() }
        for ((name, uri) in there) File(copy, name).writeBytes(read(uri))
    }

    private fun push(tree: Uri, ours: File) {
        val bytes = ours.readBytes()
        val there = files(tree)[ours.name]
        if (there != null && read(there).contentEquals(bytes)) return
        val target = there ?: DocumentsContract.createDocument(
            context.contentResolver,
            DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree)),
            "application/json", ours.name,
        ) ?: throw IOException(context.getString(R.string.folder_not_writable))
        val stream = context.contentResolver.openOutputStream(target, "wt") ?: throw IOException(context.getString(R.string.folder_not_writable))
        stream.use { it.write(bytes) }
    }

    private companion object {
        const val EVERY_MS = 60_000L
        val NAME = Regex("blindradio-favorites-[A-Za-z0-9]+\\.json")
    }
}
