package dev.sshpdf.desktop

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.provider.OpenableColumns
import android.system.Os
import androidx.activity.result.ActivityResult
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.security.MessageDigest
import java.util.Locale
import java.util.concurrent.Executors

@InvokeArg
internal class ImportArgs {
    var maxBytes: Long = 0
}

@TauriPlugin
class DocumentPicker(private val activity: Activity) : Plugin(activity) {
    private val imports = Executors.newSingleThreadExecutor()

    @Command
    fun importDocument(invoke: Invoke) {
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = "*/*"
        }
        startActivityForResult(invoke, intent, "documentSelected")
    }

    @ActivityCallback
    fun documentSelected(invoke: Invoke, result: ActivityResult) {
        val uri = result.data?.data
        if (result.resultCode != Activity.RESULT_OK || uri == null) {
            invoke.resolve(JSObject())
            return
        }

        imports.execute {
            try {
                val limit = invoke.parseArgs(ImportArgs::class.java).maxBytes
                val path = copyDocument(uri, limit)
                invoke.resolve(JSObject().put("path", path))
            } catch (error: Exception) {
                invoke.reject(error.message ?: "Could not import this file")
            }
        }
    }

    private fun copyDocument(uri: Uri, limit: Long): String {
        val resolver = activity.contentResolver
        val name = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
            ?.use { if (it.moveToFirst()) it.getString(0) else null }
            ?.substringAfterLast('/')
            ?.substringAfterLast('\\')
            ?: throw IllegalArgumentException("Could not determine the file name")
        val extension = name.substringAfterLast('.', "").lowercase(Locale.ROOT)
        require(extension in setOf("pdf", "png", "jpg", "jpeg", "webp", "md", "markdown")) {
            "Choose a PDF, image, or Markdown file"
        }
        val maxBytes = if (extension == "md" || extension == "markdown") {
            minOf(limit, 8L * 1024 * 1024)
        } else {
            limit
        }

        val key = MessageDigest.getInstance("SHA-256")
            .digest(uri.toString().toByteArray(Charsets.UTF_8))
            .joinToString("") { "%02x".format(it) }
        val directory = File(activity.filesDir, "imports/$key")
        directory.mkdirs()
        val destination = File(directory, name)
        val temporary = File.createTempFile("import-", ".tmp", directory)
        try {
            val input = resolver.openInputStream(uri)
                ?: throw IllegalArgumentException("Could not open this file")
            input.use { stream ->
                temporary.outputStream().use { output ->
                    val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
                    var total = 0L
                    while (true) {
                        val read = stream.read(buffer)
                        if (read < 0) break
                        total += read
                        require(total <= maxBytes) { "File exceeds Oryc’s size limit" }
                        output.write(buffer, 0, read)
                    }
                }
            }
            Os.rename(temporary.path, destination.path)
            return destination.absolutePath
        } finally {
            temporary.delete()
        }
    }
}
