package com.horitools.core.domain

import kotlinx.coroutines.flow.Flow

/** Terminal records only; this is persistence infrastructure, not a conversion executor. */
enum class HistoryOutcome { SUCCEEDED, FAILED, CANCELLED }

data class HistoryEntry(
    val id: String,
    val inputUri: String,
    val displayName: String,
    val outputUri: String?,
    val outcome: HistoryOutcome,
    val completedAtEpochMillis: Long,
    val errorMessage: String? = null,
) {
    init {
        require(id.isNotBlank() && id.length <= 128)
        require(inputUri.isNotBlank() && inputUri.length <= 8192)
        require(displayName.isNotBlank() && displayName.length <= 1024)
        require(outputUri == null || (outputUri.isNotBlank() && outputUri.length <= 8192))
        require(completedAtEpochMillis >= 0)
        require(errorMessage == null || errorMessage.length <= 2048)
    }
}

interface HistoryRepository {
    /** Emits newest first. Limit must be in 1..500; equal timestamps sort by ID. */
    fun observeRecent(limit: Int = 100): Flow<List<HistoryEntry>>
    suspend fun find(id: String): HistoryEntry?
    /** Replaces the record with the same stable ID. Storage failures propagate to the caller. */
    suspend fun save(entry: HistoryEntry)
    suspend fun delete(id: String)
    suspend fun clear()
}
