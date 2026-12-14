//! File logging for Kotlin receivers and services, including when the UI is closed.

use jni::{
	EnvUnowned,
	objects::{JObject, JString},
};

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_kofler_zenosyne_AppLog_nativeRecord<'local>(
	mut env: EnvUnowned<'local>,
	_logger: JObject<'local>,
	files_dir: JString<'local>,
	priority: jni::sys::jint,
	tag: JString<'local>,
	message: JString<'local>,
	trace: JString<'local>,
) {
	env.with_env(|env| -> jni::errors::Result<()> {
		let files_dir = std::path::PathBuf::from(files_dir.try_to_string(env)?);
		let level = match priority {
			6 => log::Level::Error,
			5 => log::Level::Warn,
			_ => log::Level::Info,
		};
		let tag = tag.try_to_string(env)?;
		let message = message.try_to_string(env)?;
		let trace = trace.try_to_string(env)?;
		zenosyne_core::logging::init_android(&files_dir, "android");
		zenosyne_core::logging::diagnostic(
			&tag,
			level,
			&message,
			|| serde_json::json!({"exception": (!trace.is_empty()).then_some(trace)}),
		);
		Ok(())
	})
	.resolve::<jni::errors::LogErrorAndDefault>();
}
