package com.horitools.core.data.history

import androidx.room.Entity
import androidx.room.Index
import androidx.room.PrimaryKey

@Entity(tableName = "history", indices = [Index(value = ["completedAtEpochMillis"])])
internal data class HistoryEntity(
    @PrimaryKey val id: String,
    val inputUri: String,
    val displayName: String,
    val outputUri: String?,
    val outcome: String,
    val completedAtEpochMillis: Long,
    val errorMessage: String?,
)
