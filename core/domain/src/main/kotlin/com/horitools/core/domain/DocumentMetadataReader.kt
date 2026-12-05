package com.horitools.core.domain

/** Unknown provider metadata stays null; no file content is loaded to infer it. */
data class DocumentMetadata(
    val uri: String,
    val displayName: String?,
    val mimeType: String?,
    val sizeBytes: Long?,
)

sealed interface MetadataError {
    data object InvalidUri : MetadataError
    data object PermissionDenied : MetadataError
    data object NotFound : MetadataError
    data object MetadataTooLarge : MetadataError
    data object ProviderFailure : MetadataError
}

sealed interface MetadataResult {
    data class Success(val metadata: DocumentMetadata) : MetadataResult
    data class Failure(val error: MetadataError) : MetadataResult
}

interface DocumentMetadataReader {
    /**
     * Reads metadata for an already-granted SAF content URI on IO. Does not open file bytes,
     * resolve filesystem paths, or acquire persistable permissions. Cancellation propagates.
     */
    suspend fun read(uri: String): MetadataResult
}
