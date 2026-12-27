//! Calls into the app's own Kotlin classes on Android.

use jni::{
	JValue, jni_sig, jni_str,
	objects::{JClass, JObject, JString},
};
use serde_json::Value;
use std::io;

/// Sends `request` to the static `run(Context, String)` of the app's `class`
/// and returns its answer, both JSON. `what` names the bridge in errors. An
/// answer with an `error` field is an error.
pub fn run(class: &str, request: &Value, what: &str) -> io::Result<Value> {
	call(class, request, None, what)
}

/// Like [`run`], for a class whose `run(Context, String, ByteArray)` also takes
/// a file's bytes.
pub fn run_with(class: &str, request: &Value, bytes: &[u8], what: &str) -> io::Result<Value> {
	call(class, request, Some(bytes), what)
}

fn call(class: &str, request: &Value, bytes: Option<&[u8]>, what: &str) -> io::Result<Value> {
	let context = ndk_context::android_context();
	let vm = unsafe { jni::JavaVM::from_raw(context.vm().cast()) };
	let result = vm.attach_current_thread(|env| -> jni::errors::Result<String> {
		// Borrow the runtime-owned global context without taking ownership.
		let raw_activity = context.context().cast();
		let activity = unsafe { env.as_cast_raw::<JObject>(&raw_activity) }?;
		// The app's classes are not visible to this thread's class loader.
		let loader = env
			.call_method(
				&activity,
				jni_str!("getClassLoader"),
				jni_sig!("()Ljava/lang/ClassLoader;"),
				&[],
			)?
			.l()?;
		let name = env.new_string(class)?;
		let class = env
			.call_method(
				loader,
				jni_str!("loadClass"),
				jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"),
				&[JValue::Object(&name)],
			)?
			.l()?;
		let class = JClass::cast_local(env, class)?;
		let input = env.new_string(request.to_string())?;
		let (context, input) = (JValue::Object(&activity), JValue::Object(&input));
		let output = match bytes {
			Some(bytes) => {
				let bytes = env.byte_array_from_slice(bytes)?;
				env.call_static_method(
					class,
					jni_str!("run"),
					jni_sig!("(Landroid/content/Context;Ljava/lang/String;[B)Ljava/lang/String;"),
					&[context, input, JValue::Object(&bytes)],
				)?
			}
			None => env.call_static_method(
				class,
				jni_str!("run"),
				jni_sig!("(Landroid/content/Context;Ljava/lang/String;)Ljava/lang/String;"),
				&[context, input],
			)?,
		}
		.l()?;
		JString::cast_local(env, output)?.try_to_string(env)
	});
	// Thread attachment catches Java exceptions, preserving their message and
	// stack trace while clearing them before the next request on this thread.
	let text = result.map_err(|error| io::Error::other(format!("{what}: {error}")))?;
	let value: Value = serde_json::from_str(&text).map_err(io::Error::other)?;
	if let Some(error) = value.get("error").and_then(Value::as_str) {
		return Err(io::Error::other(error.to_owned()));
	}
	Ok(value)
}
