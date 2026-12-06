package com.horitools

import android.app.Application
import android.net.Uri
import android.provider.OpenableColumns
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.horitools.core.nativebridge.*
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

class MediaViewModel(application: Application) : AndroidViewModel(application) {
    private val queue = MediaBatchController(File(application.cacheDir, "media-batches"))
    val items = queue.snapshots
    private val _notice = MutableStateFlow<String?>(null)
    val notice = _notice.asStateFlow()
    private val _exporting = MutableStateFlow(false)
    val exporting = _exporting.asStateFlow()
    var exportItem: MediaBatchItem? = null

    fun enqueue(uris: List<Uri>, options: MediaOptions, inspect: Boolean = false) {
        val operation = if (inspect) MediaOperation.Inspect else when (options.mode) {
            "Audio" -> MediaOperation.Audio(options.audio())
            "Video" -> MediaOperation.Video(options.video())
            "Remux" -> MediaOperation.Remux(options.container)
            else -> MediaOperation.Thumbnail
        }
        val resolver = getApplication<Application>().contentResolver
        viewModelScope.launch(Dispatchers.IO) {
            uris.forEach { uri ->
                try {
                    val name = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
                        if (it.moveToFirst()) it.getString(0) else null
                    } ?: "media"
                    queue.enqueue(name, operation) { resolver.openInputStream(uri) ?: error("Cannot open selected document") }
                } catch (e: Exception) { _notice.value = "Cannot add document: ${e.message}" }
            }
        }
    }
    fun cancel(id: String) = queue.cancel(id)
    fun cancelAll() = queue.cancelAll()
    fun export(uri: Uri?) {
        val item = exportItem
        exportItem = null
        val result = item?.result
        if (uri == null || item == null || result == null) return
        _exporting.value = true
        viewModelScope.launch {
            val resolver = getApplication<Application>().contentResolver
            try {
                withContext(Dispatchers.IO) {
                    resolver.openOutputStream(uri, "w")?.use { output -> result.inputStream().use { it.copyTo(output) } }
                        ?: error("Cannot open destination")
                }
                _notice.value = "Saved ${item.name}"
            } catch (e: Exception) {
                withContext(kotlinx.coroutines.NonCancellable + Dispatchers.IO) {
                    try { android.provider.DocumentsContract.deleteDocument(resolver, uri) } catch (_: Exception) { }
                }
                _notice.value = "Save failed: ${e.message}. The private converted result remains available to retry."
            } finally { _exporting.value = false }
        }
    }
    override fun onCleared() { queue.close() }
}
