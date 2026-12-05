mod handles;

use std::panic::{catch_unwind, AssertUnwindSafe};

use hori_engine::{ConversionEngine, ConversionRequest};
use jni::objects::{JObject, JString, JValue};
use jni::sys::{jlong, jstring};
use jni::JNIEnv;
use serde_json::{json, Value};

// Every exported entry is enclosed, including registry and JNI allocation operations.
fn boundary<T: Default>(
    env: &mut JNIEnv,
    action: impl FnOnce(&mut JNIEnv) -> Result<T, String>,
) -> T {
    let result = catch_unwind(AssertUnwindSafe(|| action(env)));
    match result {
        Ok(Ok(value)) => value,
        failure => {
            let message = match failure {
                Ok(Err(message)) => message,
                _ => "Native bridge panic contained".into(),
            };
            let _ = env.throw_new("java/lang/IllegalStateException", message);
            T::default()
        }
    }
}

fn error(code: &str, message: &str) -> Value {
    json!({"ok": false, "error": {"code": code, "message": message}})
}

#[no_mangle]
pub extern "system" fn Java_com_horitools_core_nativebridge_NativeBindings_engineInfo(
    mut env: JNIEnv,
    _receiver: JObject,
) -> jstring {
    boundary(&mut env, |env| {
        let json = serde_json::to_string(&hori_engine::engine_info()).map_err(|e| e.to_string())?;
        env.new_string(json)
            .map(|value| value.into_raw())
            .map_err(|e| e.to_string())
    })
}

#[no_mangle]
pub extern "system" fn Java_com_horitools_core_nativebridge_NativeBindings_createJob(
    mut env: JNIEnv,
    _receiver: JObject,
) -> jlong {
    boundary(&mut env, |_| handles::create())
}

#[no_mangle]
pub extern "system" fn Java_com_horitools_core_nativebridge_NativeBindings_cancel(
    mut env: JNIEnv,
    _receiver: JObject,
    handle: jlong,
) {
    boundary(&mut env, |_| {
        handles::cancel(handle);
        Ok(())
    });
}

#[no_mangle]
pub extern "system" fn Java_com_horitools_core_nativebridge_NativeBindings_release(
    mut env: JNIEnv,
    _receiver: JObject,
    handle: jlong,
) {
    boundary(&mut env, |_| {
        handles::release(handle);
        Ok(())
    });
}

#[no_mangle]
pub extern "system" fn Java_com_horitools_core_nativebridge_NativeBindings_convert(
    mut env: JNIEnv,
    _receiver: JObject,
    handle: jlong,
    request: JString,
    callback: JObject,
) -> jstring {
    boundary(&mut env, |env| {
        let outcome = catch_unwind(AssertUnwindSafe(|| convert(env, handle, request, callback)))
            .unwrap_or_else(|_| error("internal", "Native conversion panic contained"));
        env.new_string(outcome.to_string())
            .map(|value| value.into_raw())
            .map_err(|e| e.to_string())
    })
}

fn convert(env: &mut JNIEnv, handle: jlong, request: JString, callback: JObject) -> Value {
    let job = match handles::claim(handle) {
        Ok(job) => job,
        Err(code) => return error(code, "Job handle is invalid or already consumed"),
    };
    let text: String = match env.get_string(&request) {
        Ok(text) => text.into(),
        Err(_) => return error("invalidRequest", "Request must be a Java string"),
    };
    let request: ConversionRequest = match serde_json::from_str(&text) {
        Ok(request) => request,
        Err(e) => return error("invalidRequest", &e.to_string()),
    };
    let mut callback_failed = false;
    let result = ConversionEngine::new().convert(&request, &job.cancel, |progress| {
        if callback_failed {
            return;
        }
        // The callback is borrowed for this call only. Each event's string is
        // removed before the next event, including when Java throws.
        let sent: jni::errors::Result<()> = env.with_local_frame(8, |env| {
            let text = env.new_string(serde_json::to_string(&progress).expect("progress JSON"))?;
            env.call_method(
                &callback,
                "onProgress",
                "(Ljava/lang/String;)V",
                &[JValue::Object(text.as_ref())],
            )?;
            Ok(())
        });
        if sent.is_err() {
            let _ = env.exception_clear();
            callback_failed = true;
            job.cancel.cancel();
        }
    });
    if callback_failed {
        return error(
            "callbackFailed",
            "Progress listener failed; output may exist after complete",
        );
    }
    match result {
        Ok(result) => json!({"ok": true, "result": result}),
        Err(error) => json!({"ok": false, "error": error}),
    }
}
