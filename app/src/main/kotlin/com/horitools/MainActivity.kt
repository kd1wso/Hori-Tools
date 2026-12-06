package com.horitools

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.viewmodel.compose.viewModel
import com.horitools.core.nativebridge.*

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent { MaterialTheme { Surface(Modifier.fillMaxSize()) { MediaScreen() } } }
    }
}

@Composable
fun MediaScreen(model: MediaViewModel = viewModel()) {
    var options by remember { mutableStateOf(MediaOptions()) }
    var selectedOptions by remember { mutableStateOf(options) }
    var inspecting by remember { mutableStateOf(false) }
    val batch by model.items.collectAsState()
    val notice by model.notice.collectAsState()
    val exporting by model.exporting.collectAsState()
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) {
        model.enqueue(it, selectedOptions, inspecting)
    }
    val export = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { model.export(it) }
    LazyColumn(Modifier.safeDrawingPadding().padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        item {
            Text("Hori Tools", style = MaterialTheme.typography.headlineLarge)
            Text("Audio and video", style = MaterialTheme.typography.titleLarge)
            Text("Files are processed offline. Results stay in private temporary storage until saved. Keep this screen open during processing; leaving the app permanently clears temporary results.")
        }
        item { MediaSettings(options) { options = it } }
        item {
            Button(enabled = options.validate() == null, onClick = {
                selectedOptions = options; inspecting = false; picker.launch(arrayOf("audio/*", "video/*", "application/ogg"))
            }) { Text("Choose files and convert") }
            OutlinedButton(onClick = {
                selectedOptions = options; inspecting = true; picker.launch(arrayOf("*/*"))
            }) { Text("Inspect files") }
        }
        notice?.let { item { Text(it) } }
        if (batch.isNotEmpty()) item {
            val finished = batch.count { it.state in setOf(MediaBatchState.SUCCEEDED, MediaBatchState.FAILED, MediaBatchState.CANCELLED) }
            Text("Batch: $finished / ${batch.size} finished", style = MaterialTheme.typography.titleMedium)
            LinearProgressIndicator(progress = { batch.sumOf { if (it.state in setOf(MediaBatchState.SUCCEEDED, MediaBatchState.FAILED, MediaBatchState.CANCELLED)) 100 else it.progressPercent }.toFloat() / (batch.size * 100) }, modifier = Modifier.fillMaxWidth())
            OutlinedButton(onClick = model::cancelAll, enabled = finished != batch.size) { Text("Cancel unfinished files") }
        }
        items(batch, key = { it.id }) { item ->
            Card(Modifier.fillMaxWidth()) {
                Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(item.name, style = MaterialTheme.typography.titleMedium)
                    Text("${item.state} · ${item.progressPercent}%")
                    if (item.state == MediaBatchState.RUNNING || item.state == MediaBatchState.STAGING) {
                        LinearProgressIndicator(progress = { item.progressPercent / 100f }, modifier = Modifier.fillMaxWidth())
                    }
                    item.inspection?.let { info ->
                        Text("${info.format} · " + if (info.durationUs >= 0) "${info.durationUs / 1000} ms" else "unknown duration")
                        info.streams.forEach { stream -> Text("Stream ${stream.index}: ${stream.type} / ${stream.codec}" + if (stream.width > 0) " · ${stream.width}×${stream.height}" else " · ${stream.sampleRate} Hz / ${stream.channels} channels") }
                        val audio = item.operation as? MediaOperation.Audio
                        audio?.settings?.estimatedBytes(info.durationUs)?.let { Text("Estimated output: $it bytes (approximate)") }
                    }
                    item.error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
                    if (item.state in setOf(MediaBatchState.QUEUED, MediaBatchState.STAGING, MediaBatchState.RUNNING)) {
                        OutlinedButton(onClick = { model.cancel(item.id) }) { Text("Cancel file") }
                    }
                    if (item.state == MediaBatchState.SUCCEEDED && item.result != null) {
                        Button(enabled = !exporting, onClick = {
                            model.exportItem = item
                            export.launch(item.name.substringBeforeLast('.', item.name) + "." + item.operation.outputExtension)
                        }) { Text("Save result") }
                    }
                }
            }
        }
    }
}
