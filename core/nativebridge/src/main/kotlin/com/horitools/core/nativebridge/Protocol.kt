package com.horitools.core.nativebridge

import org.json.JSONArray
import org.json.JSONObject

data class Capability(val id: String, val inputMime: String, val outputMime: String)
data class ImageFormatCapability(
    val format: String,
    val decode: Boolean,
    val encode: Boolean,
    val transparency: Boolean,
    val qualityControl: Boolean,
    val limitation: String,
)
data class EngineCapabilities(
    val protocolVersion: Int,
    val engineVersion: String,
    val capabilities: List<Capability>,
    val imageFormats: List<ImageFormatCapability> = emptyList(),
) {
    internal companion object {
        fun decode(json: JSONObject): EngineCapabilities {
            val routes = json.getJSONArray("capabilities")
            return EngineCapabilities(json.getInt("protocolVersion"), json.getString("engineVersion"),
                List(routes.length()) { index ->
                    val route = routes.getJSONObject(index)
                    Capability(route.getString("id"), route.getString("inputMime"), route.getString("outputMime"))
                }, json.optJSONArray("imageFormats")?.let { formats ->
                    List(formats.length()) { index ->
                        val format = formats.getJSONObject(index)
                        ImageFormatCapability(format.getString("format"), format.getBoolean("decode"),
                            format.getBoolean("encode"), format.getBoolean("transparency"),
                            format.getBoolean("quality_control"), format.getString("limitation"))
                    }
                } ?: emptyList())
        }
    }
}

data class ConversionLimits(val inputBytes: Long = 64L * 1024 * 1024, val outputBytes: Long = 64L * 1024 * 1024) {
    init { require(inputBytes >= 0 && outputBytes >= 0) }
}

/** Page numbers are 1-based; an empty selection means every page. */
data class DocumentOptions(
    val pages: List<Int> = emptyList(),
    val pageWidthPt: Float = 595f,
    val pageHeightPt: Float = 842f,
    val marginPt: Float = 48f,
    val sheetIndex: Int = 0,
) {
    init {
        require(pages.all { it > 0 } && sheetIndex >= 0)
        require(pageWidthPt.isFinite() && pageHeightPt.isFinite() && marginPt.isFinite())
        require(marginPt >= 0 && pageWidthPt > 2 * marginPt && pageHeightPt > 2 * marginPt)
    }
    internal fun encode() = JSONObject().put("pages", JSONArray(pages))
        .put("pageWidthPt", pageWidthPt).put("pageHeightPt", pageHeightPt)
        .put("marginPt", marginPt).put("sheetIndex", sheetIndex)
}

enum class ImageQualityPreset(val wire: String) { SMALL("small"), BALANCED("balanced"), BEST("best") }

data class ImageOptions(
    val quality: Int = 85,
    val preset: ImageQualityPreset? = null,
    val width: Int? = null,
    val height: Int? = null,
    val preserveAspectRatio: Boolean = true,
    val rotation: Int = 0,
    val correctOrientation: Boolean = true,
    val background: List<Int> = listOf(255, 255, 255),
) {
    init {
        require(quality in 1..100 && rotation in listOf(0, 90, 180, 270))
        require(width == null || width > 0)
        require(height == null || height > 0)
        require(background.size == 3 && background.all { it in 0..255 })
    }
    internal fun encode() = JSONObject().put("quality", quality).put("preset", preset?.wire)
        .put("width", width).put("height", height).put("preserveAspectRatio", preserveAspectRatio)
        .put("rotation", rotation).put("correctOrientation", correctOrientation)
        .put("background", JSONArray(background))
}

data class ConversionOptions(val image: ImageOptions? = null, val document: DocumentOptions? = null) {
    init { require(image == null || document == null) }
    internal fun encode() = JSONObject().put("image", image?.encode()).put("document", document?.encode())
}

/** Paths must be app-accessible files, not content URIs. Destination must not exist. */
data class ConversionRequest(
    val converterId: String,
    val input: String,
    val output: String,
    val limits: ConversionLimits = ConversionLimits(),
    val options: ConversionOptions = ConversionOptions(),
) {
    internal fun encode(): String = JSONObject().put("converterId", converterId)
        .put("input", input).put("output", output).put("options", options.encode())
        .put("limits", JSONObject().put("inputBytes", limits.inputBytes).put("outputBytes", limits.outputBytes))
        .toString()
}

data class ConversionResult(
    val converterId: String,
    val output: String,
    val inputBytes: Long,
    val outputBytes: Long,
    val warnings: List<String> = emptyList(),
)
enum class ConversionErrorCode(val wire: String) {
    UNSUPPORTED_CONVERSION("unsupportedConversion"), UNSUPPORTED_CONTENT("unsupportedContent"),
    INVALID_REQUEST("invalidRequest"), INVALID_INPUT("invalidInput"), INVALID_OUTPUT("invalidOutput"),
    INPUT_MISSING("inputMissing"), INPUT_LIMIT("inputLimit"), OUTPUT_LIMIT("outputLimit"),
    OUTPUT_EXISTS("outputExists"), MISSING_PARENT("missingParent"), CANCELLED("cancelled"), IO("io"),
    INVALID_HANDLE("invalidHandle"), JOB_ALREADY_USED("jobAlreadyUsed"), CALLBACK_FAILED("callbackFailed"),
    INTERNAL("internal"), UNKNOWN("unknown"),
}
data class ConversionError(val code: ConversionErrorCode, val message: String, val wireCode: String = code.wire)
sealed interface ConversionOutcome {
    data class Success(val result: ConversionResult) : ConversionOutcome
    data class Failure(val error: ConversionError) : ConversionOutcome
    companion object {
        internal fun decode(json: JSONObject): ConversionOutcome = if (json.getBoolean("ok")) {
            val result = json.getJSONObject("result")
            Success(ConversionResult(result.getString("converterId"), result.getString("output"),
                result.getLong("inputBytes"), result.getLong("outputBytes"),
                result.optJSONArray("warnings")?.let { warnings ->
                    List(warnings.length()) { warnings.getString(it) }
                } ?: emptyList()))
        } else {
            val error = json.getJSONObject("error")
            val wire = error.getString("code")
            Failure(ConversionError(ConversionErrorCode.entries.firstOrNull { it.wire == wire }
                ?: ConversionErrorCode.UNKNOWN, error.getString("message"), wire))
        }
    }
}
enum class ProgressStage(val wire: String) {
    READING("reading"), CONVERTING("converting"), VALIDATING("validating"), COMMITTING("committing"), COMPLETE("complete"),
}
data class ConversionProgress(val stage: ProgressStage, val bytes: Long) {
    internal companion object {
        fun decode(json: JSONObject) = ConversionProgress(
            ProgressStage.entries.first { it.wire == json.getString("stage") }, json.getLong("bytes"))
    }
}
