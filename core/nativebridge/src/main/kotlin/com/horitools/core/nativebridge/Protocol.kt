package com.horitools.core.nativebridge

import org.json.JSONObject

data class Capability(val id: String, val inputMime: String, val outputMime: String)
data class EngineCapabilities(val protocolVersion: Int, val engineVersion: String, val capabilities: List<Capability>) {
    internal companion object {
        fun decode(json: JSONObject): EngineCapabilities {
            val routes = json.getJSONArray("capabilities")
            return EngineCapabilities(json.getInt("protocolVersion"), json.getString("engineVersion"),
                List(routes.length()) { index ->
                    val route = routes.getJSONObject(index)
                    Capability(route.getString("id"), route.getString("inputMime"), route.getString("outputMime"))
                })
        }
    }
}

data class ConversionLimits(val inputBytes: Long = 64L * 1024 * 1024, val outputBytes: Long = 64L * 1024 * 1024) {
    init { require(inputBytes >= 0 && outputBytes >= 0) }
}

/** Paths must be app-accessible files, not content URIs. Destination must not exist. */
data class ConversionRequest(
    val converterId: String,
    val input: String,
    val output: String,
    val limits: ConversionLimits = ConversionLimits(),
) {
    internal fun encode(): String = JSONObject().put("converterId", converterId)
        .put("input", input).put("output", output)
        .put("limits", JSONObject().put("inputBytes", limits.inputBytes).put("outputBytes", limits.outputBytes))
        .toString()
}

data class ConversionResult(val converterId: String, val output: String, val inputBytes: Long, val outputBytes: Long)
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
                result.getLong("inputBytes"), result.getLong("outputBytes")))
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
