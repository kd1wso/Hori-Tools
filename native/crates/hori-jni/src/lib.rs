use jni::{objects::JObject, sys::jstring, JNIEnv};

#[no_mangle]
pub extern "system" fn Java_com_horitools_core_nativebridge_NativeBindings_engineInfo(
    mut env: JNIEnv,
    _receiver: JObject,
) -> jstring {
    let result = std::panic::catch_unwind(|| serde_json::to_string(&hori_engine::engine_info()));
    match result {
        Ok(Ok(json)) => match env.new_string(json) {
            Ok(value) => value.into_raw(),
            Err(_) => {
                let _ = env.throw_new(
                    "java/lang/IllegalStateException",
                    "Cannot allocate engine response",
                );
                std::ptr::null_mut()
            }
        },
        _ => {
            let _ = env.throw_new(
                "java/lang/IllegalStateException",
                "Engine initialization failed",
            );
            std::ptr::null_mut()
        }
    }
}
