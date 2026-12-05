package com.horitools.core.data

import android.content.Context
import com.horitools.core.data.history.HistoryDatabase
import com.horitools.core.data.history.RoomHistoryRepository
import com.horitools.core.data.saf.SafDocumentMetadataReader
import com.horitools.core.domain.DocumentMetadataReader
import com.horitools.core.domain.HistoryRepository

/** Own one instance per application. Database creation is lazy and Room opens it off main. */
class DataContainer(context: Context) : AutoCloseable {
    private val applicationContext = context.applicationContext
    private val databaseDelegate = lazy { HistoryDatabase.create(applicationContext) }
    private val database by databaseDelegate

    val historyRepository: HistoryRepository by lazy { RoomHistoryRepository(database.historyDao()) }
    val documentMetadataReader: DocumentMetadataReader by lazy {
        SafDocumentMetadataReader(applicationContext.contentResolver)
    }

    /** For controlled shutdown/tests after all consumers have stopped; do not close per activity. */
    override fun close() {
        if (databaseDelegate.isInitialized()) database.close()
    }
}
