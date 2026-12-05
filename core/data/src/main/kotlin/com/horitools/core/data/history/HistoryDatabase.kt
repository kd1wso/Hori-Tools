package com.horitools.core.data.history

import android.content.Context
import androidx.room.Database
import androidx.room.Room
import androidx.room.RoomDatabase

@Database(entities = [HistoryEntity::class], version = 1, exportSchema = true)
internal abstract class HistoryDatabase : RoomDatabase() {
    abstract fun historyDao(): HistoryDao

    companion object {
        fun create(context: Context): HistoryDatabase = Room.databaseBuilder(
            context.applicationContext,
            HistoryDatabase::class.java,
            "hori-history.db",
        ).build()
    }
}
