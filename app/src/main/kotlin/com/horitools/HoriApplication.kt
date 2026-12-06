package com.horitools

import android.app.Application

class HoriApplication : Application() {
    val container: AppContainer by lazy { AppContainer(this) }
    override fun onCreate() {
        super.onCreate()
        // Before any controller exists in this process, reclaim interrupted private batches.
        java.io.File(cacheDir, "media-batches").listFiles()?.forEach { it.deleteRecursively() }
    }
}
