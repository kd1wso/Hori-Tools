package com.horitools.core.data.saf

import android.content.ContentResolver
import android.net.Uri
import android.os.CancellationSignal
import android.os.OperationCanceledException
import android.provider.OpenableColumns
import com.horitools.core.domain.DocumentMetadata
import com.horitools.core.domain.DocumentMetadataReader
import com.horitools.core.domain.MetadataError
import com.horitools.core.domain.MetadataResult
import java.io.FileNotFoundException
import java.io.IOException
import kotlin.coroutines.resume
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext

class SafDocumentMetadataReader(
    private val resolver: ContentResolver,
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
) : DocumentMetadataReader {
    override suspend fun read(uri: String): MetadataResult = withContext<MetadataResult>(ioDispatcher) {
        if (uri.length > MAX_URI_LENGTH) return@withContext failure(MetadataError.InvalidUri)
        val parsed = Uri.parse(uri)
        if (parsed.scheme != ContentResolver.SCHEME_CONTENT || parsed.authority.isNullOrBlank()) {
            return@withContext failure(MetadataError.InvalidUri)
        }
        suspendCancellableCoroutine<MetadataResult> { continuation ->
            val signal = CancellationSignal()
            continuation.invokeOnCancellation { signal.cancel() }
            val result = try {
                signal.throwIfCanceled()
                readMetadata(parsed, signal)
            } catch (error: CancellationException) {
                throw error
            } catch (error: OperationCanceledException) {
                if (!continuation.isActive) return@suspendCancellableCoroutine
                failure(MetadataError.ProviderFailure)
            } catch (error: SecurityException) {
                failure(MetadataError.PermissionDenied)
            } catch (error: FileNotFoundException) {
                failure(MetadataError.NotFound)
            } catch (error: IOException) {
                failure(MetadataError.ProviderFailure)
            } catch (error: RuntimeException) {
                failure(MetadataError.ProviderFailure)
            }
            continuation.resume(result)
        }
    }

    private fun readMetadata(uri: Uri, signal: CancellationSignal): MetadataResult {
        // A fixed projection and one row bound the metadata consumed by this reader.
        // Providers may ignore cancellation; no hard deadline is claimed for provider IPC.
        var name: String? = null
        var size: Long? = null
        val cursor = resolver.query(
            uri,
            arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE),
            null,
            null,
            null,
            signal,
        ) ?: return failure(MetadataError.ProviderFailure)
        cursor.use {
            if (!it.moveToFirst()) return failure(MetadataError.NotFound)
            val nameIndex = it.getColumnIndex(OpenableColumns.DISPLAY_NAME)
            if (nameIndex >= 0 && !it.isNull(nameIndex)) {
                name = it.getString(nameIndex)?.takeIf(String::isNotBlank)
                if ((name?.length ?: 0) > MAX_NAME_LENGTH) {
                    return failure(MetadataError.MetadataTooLarge)
                }
            }
            val sizeIndex = it.getColumnIndex(OpenableColumns.SIZE)
            if (sizeIndex >= 0 && !it.isNull(sizeIndex)) {
                size = it.getLong(sizeIndex).takeIf { bytes -> bytes >= 0 }
            }
        }
        signal.throwIfCanceled()
        val mimeType = resolver.getType(uri)?.takeIf(String::isNotBlank)
        signal.throwIfCanceled()
        if ((mimeType?.length ?: 0) > MAX_MIME_LENGTH) {
            return failure(MetadataError.MetadataTooLarge)
        }
        return MetadataResult.Success(DocumentMetadata(uri.toString(), name, mimeType, size))
    }

    private fun failure(error: MetadataError) = MetadataResult.Failure(error)

    private companion object {
        const val MAX_URI_LENGTH = 8192
        const val MAX_NAME_LENGTH = 1024
        const val MAX_MIME_LENGTH = 255
    }
}
