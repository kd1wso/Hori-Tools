package com.horitools

import android.content.Context
import com.horitools.core.data.DataContainer
import com.horitools.core.domain.DocumentMetadataReader
import com.horitools.core.domain.HistoryRepository

/** Create once in Application and pass dependencies explicitly to presentation consumers. */
class AppContainer(context: Context) : AutoCloseable {
    private val data = DataContainer(context.applicationContext)
    val historyRepository: HistoryRepository get() = data.historyRepository
    val documentMetadataReader: DocumentMetadataReader get() = data.documentMetadataReader

    /** Only close after application-scoped work has stopped (typically in tests). */
    override fun close() = data.close()
}
