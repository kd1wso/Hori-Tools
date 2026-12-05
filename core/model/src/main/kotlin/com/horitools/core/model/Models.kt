package com.horitools.core.model

data class Capability(val id: String, val inputMime: String, val outputMime: String)
sealed interface AppError {
    data object NativeUnavailable : AppError
    data object UnsupportedConversion : AppError
    data class InvalidInput(val reason: String) : AppError
}