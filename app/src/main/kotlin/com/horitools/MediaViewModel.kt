package com.horitools

import android.app.Application
import android.net.Uri
import android.provider.OpenableColumns
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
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
    var options by mutableStateOf(MediaOptions())
    var selectedOptions = options
    var inspecting = false
    var pickerPending = false
    private var admissionGeneration = 0

    fun enqueue(uris: List<Uri>, options: MediaOptions, inspect: Boolean = false) {
        if (!pickerPending) { _notice.value = "File selection was interrupted. Please select files again."; return }
        pickerPending = false
        val generation = admissionGeneration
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
                    withContext(Dispatchers.Main) {
                        if (generation == admissionGeneration) {
                            queue.enqueue(name, operation) { resolver.openInputStream(uri) ?: error("Cannot open selected document") }
                        }
                    }
                } catch (e: Exception) { _notice.value = "Cannot add document: ${e.message}" }
            }
        }
    }
    fun cancel(id: String) = queue.cancel(id)
    fun cancelAll() { admissionGeneration++; queue.cancelAll() }
    fun export(uri: Uri?) {
        val item = exportItem
        exportItem = null
        val result = item?.result
        if (uri == null) return
        if (item == null || result == null) {
            viewModelScope.launch(Dispatchers.IO) {
                val removed = runCatching { android.provider.DocumentsContract.deleteDocument(getApplication<Application>().contentResolver, uri) }.getOrDefault(false)
                _notice.value = if (removed) "Save interrupted; empty destination removed. Please convert again." else "Save interrupted. Please remove the empty destination document."
            }
            return
        }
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
                val removed = withContext(kotlinx.coroutines.NonCancellable + Dispatchers.IO) {
                    runCatching { android.provider.DocumentsContract.deleteDocument(resolver, uri) }.getOrDefault(false)
                }
                _notice.value = "Save failed: ${e.message}. The private converted result remains available to retry." +
                    if (removed) " Incomplete destination removed." else " The document provider could not remove the incomplete destination; delete it before retrying."
            } finally { _exporting.value = false }
        }
    }
    override fun onCleared() { queue.close() }
}
