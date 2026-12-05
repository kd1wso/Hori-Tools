package com.horitools.core.nativebridge

internal object NativeBindings {
    external fun engineInfo(): String
}

/** Call from a worker dispatcher. No Android component references cross JNI. */
class NativeBridge {
    fun engineInfo(): String = try {
        System.loadLibrary("hori_jni")
        NativeBindings.engineInfo()
    } catch (_: LinkageError) {
        "Native engine unavailable"
    } catch (_: RuntimeException) {
        "Native engine initialization failed"
    }
}