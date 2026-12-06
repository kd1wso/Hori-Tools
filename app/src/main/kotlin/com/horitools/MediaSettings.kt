package com.horitools

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.horitools.core.nativebridge.MediaBackend

/** Settings stay visible before consent and are snapshotted for each queued file. */
data class MediaOptions(
    val mode: String = "Audio",
    val audioFormat: MediaBackend.AudioFormat = MediaBackend.AudioFormat.FLAC,
    val container: MediaBackend.Container = MediaBackend.Container.MKV,
    val rate: String = "48000", val channels: String = "2", val bitrate: String = "192000",
    val stream: String = "-1", val width: String = "1280", val height: String = "720",
    val videoBitrate: String = "2000000", val fps: String = "30", val consent: Boolean = false,
) {
    fun audio() = MediaBackend.AudioSettings(audioFormat, rate.toInt(), channels.toInt(), bitrate.toInt(), stream.toInt(), consent)
    fun video() = MediaBackend.VideoSettings(width.toInt(), height.toInt(), videoBitrate.toInt(), fps.toInt(), consent)
    val lossy: Boolean get() = mode == "Video" || mode == "Thumbnail" || (mode == "Audio" && audioFormat.lossy)
    fun validate(): String? = try {
        when (mode) { "Audio" -> audio(); "Video" -> video(); "Thumbnail" -> require(consent) { "Accept JPEG quality loss" } }
        null
    } catch (e: IllegalArgumentException) { e.message ?: "Check numeric settings" }
}

@Composable
internal fun Choice(label: String, values: List<String>, selected: String, onSelect: (String) -> Unit) {
    var expanded by remember { mutableStateOf(false) }
    Box {
        OutlinedButton(onClick = { expanded = true }) { Text("$label: $selected") }
        DropdownMenu(expanded, onDismissRequest = { expanded = false }) {
            values.forEach { value -> DropdownMenuItem(text = { Text(value) }, onClick = { onSelect(value); expanded = false }) }
        }
    }
}

@Composable
fun MediaSettings(options: MediaOptions, change: (MediaOptions) -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Choice("Operation", listOf("Audio", "Video", "Remux", "Thumbnail"), options.mode) { change(options.copy(mode = it, consent = false)) }
        when (options.mode) {
            "Audio" -> {
                Choice("Output", MediaBackend.AudioFormat.entries.map { it.name }, options.audioFormat.name) {
                    change(options.copy(audioFormat = MediaBackend.AudioFormat.valueOf(it), consent = false))
                }
                Text("Audio conversion / extraction. PCM is 16-bit; metadata preservation depends on the container.")
                Choice("Sample rate (Hz)", listOf("8000", "16000", "22050", "32000", "44100", "48000", "96000"), options.rate) { change(options.copy(rate = it, consent = false)) }
                Choice("Channels", listOf("1", "2"), options.channels) { change(options.copy(channels = it, consent = false)) }
                Choice("AAC bitrate (bit/s)", listOf("96000", "192000", "320000"), options.bitrate) { change(options.copy(bitrate = it, consent = false)) }
                OutlinedTextField(options.stream, { change(options.copy(stream = it)) }, label = { Text("Audio stream index (-1: single stream)") }, singleLine = true)
            }
            "Video" -> {
                Text("MP4 / MPEG-4 Part 2, software encoding. AAC audio is copied. Choose dimensions with the source aspect ratio; unsupported streams fail explicitly.")
                OutlinedTextField(options.width, { change(options.copy(width = it, consent = false)) }, label = { Text("Width (even, 2–1920)") }, singleLine = true)
                OutlinedTextField(options.height, { change(options.copy(height = it, consent = false)) }, label = { Text("Height (even, 2–1080)") }, singleLine = true)
                OutlinedTextField(options.videoBitrate, { change(options.copy(videoBitrate = it, consent = false)) }, label = { Text("Video bitrate (bit/s)") }, singleLine = true)
                OutlinedTextField(options.fps, { change(options.copy(fps = it, consent = false)) }, label = { Text("Frames per second (1–60)") }, singleLine = true)
            }
            "Remux" -> {
                Choice("Container", MediaBackend.Container.entries.map { it.name }, options.container.name) { change(options.copy(container = MediaBackend.Container.valueOf(it))) }
                Text("Copies all audio/video streams without encoding. Incompatible codecs or extra stream types are reported per file.")
            }
            "Thumbnail" -> Text("First decoded video frame → JPEG (up to 1280 px wide).")
        }
        if (options.lossy) Row {
            Checkbox(options.consent, { change(options.copy(consent = it)) })
            Text("I accept quality loss with the displayed output settings", Modifier.padding(top = 12.dp))
        }
        options.validate()?.let { Text(it, color = MaterialTheme.colorScheme.error) }
    }
}
