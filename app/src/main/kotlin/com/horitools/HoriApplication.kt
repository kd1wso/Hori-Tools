package com.horitools

import android.app.Application

class HoriApplication : Application() {
    val container: AppContainer by lazy { AppContainer(this) }
}
