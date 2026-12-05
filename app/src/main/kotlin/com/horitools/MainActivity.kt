package com.horitools

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.horitools.core.nativebridge.NativeBridge
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            MaterialTheme {
                var engine by remember { mutableStateOf("Loading engine.") }
                LaunchedEffect(Unit) {
                    engine = withContext(Dispatchers.IO) { NativeBridge().engineInfo() }
                }
                Surface(modifier = Modifier.fillMaxSize()) {
                    Column(Modifier.safeDrawingPadding().padding(24.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
                        Text("Hori Tools", style = MaterialTheme.typography.headlineLarge)
                        Text("Offline file conversion", style = MaterialTheme.typography.titleMedium)
                        Text("Foundation build", style = MaterialTheme.typography.labelLarge)
                        Text(engine)
                        Text("Converters will appear here after their implementations pass validation.")
                    }
                }
            }
        }
    }
}