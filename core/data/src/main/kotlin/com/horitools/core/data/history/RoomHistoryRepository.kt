package com.horitools.core.data.history

import com.horitools.core.domain.HistoryEntry
import com.horitools.core.domain.HistoryOutcome
import com.horitools.core.domain.HistoryRepository
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.map

internal class RoomHistoryRepository(private val dao: HistoryDao) : HistoryRepository {
    override fun observeRecent(limit: Int): Flow<List<HistoryEntry>> {
        require(limit in 1..500)
        return dao.observeRecent(limit).map { entries -> entries.map { it.toDomain() } }
    }

    override suspend fun find(id: String): HistoryEntry? = dao.find(id)?.toDomain()

    override suspend fun save(entry: HistoryEntry) = dao.save(
        HistoryEntity(
            id = entry.id,
            inputUri = entry.inputUri,
            displayName = entry.displayName,
            outputUri = entry.outputUri,
            outcome = entry.outcome.name,
            completedAtEpochMillis = entry.completedAtEpochMillis,
            errorMessage = entry.errorMessage,
        ),
    )

    override suspend fun delete(id: String) = dao.delete(id)
    override suspend fun clear() = dao.clear()

    private fun HistoryEntity.toDomain() = HistoryEntry(
        id = id,
        inputUri = inputUri,
        displayName = displayName,
        outputUri = outputUri,
        outcome = HistoryOutcome.valueOf(outcome),
        completedAtEpochMillis = completedAtEpochMillis,
        errorMessage = errorMessage,
    )
}
