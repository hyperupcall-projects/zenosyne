//! Getting the app ready on Android before anything is drawn: its private folders,
//! the log file, and output that would otherwise be lost.

use super::*;

pub(crate) fn start_android_logging(component: &'static str) {
	let files = prepare_android_storage();
	forward_output_to_logcat();
	if let Some(files) = files {
		zenosyne_core::logging::init_android(&files, component);
	} else {
		zenosyne_core::logging::init(component);
		log::warn!("Could not resolve Android's private files directory");
	}
}

/// Android sends a native library's stdout and stderr to /dev/null, which
/// hides every `eprintln!` and panic message. Pipe both into logcat, line by
/// line, under the "Zenosyne" tag. Starts threads, so call it after
/// `prepare_android_storage`.
fn forward_output_to_logcat() {
	use std::ffi::{CString, c_char, c_int};
	use std::io::{BufRead, BufReader};
	use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

	#[link(name = "log")]
	unsafe extern "C" {
		fn __android_log_write(priority: c_int, tag: *const c_char, text: *const c_char) -> c_int;
	}
	const INFO: c_int = 4;
	const WARN: c_int = 5;

	static FORWARDED: std::sync::Once = std::sync::Once::new();
	FORWARDED.call_once(|| {
		for (target, priority) in [(libc::STDOUT_FILENO, INFO), (libc::STDERR_FILENO, WARN)] {
			let mut ends = [0; 2];
			// SAFETY: `ends` has room for the two descriptors `pipe` writes.
			if unsafe { libc::pipe(ends.as_mut_ptr()) } != 0 {
				continue;
			}
			// SAFETY: `pipe` succeeded, so both are open and owned only here.
			let (read, write) =
				unsafe { (OwnedFd::from_raw_fd(ends[0]), OwnedFd::from_raw_fd(ends[1])) };
			// Start the reader first: redirecting into a pipe nobody reads
			// would fail every later write to stdout or stderr.
			let reader = std::thread::Builder::new()
				.name("logcat".into())
				.spawn(move || {
					let mut lines = BufReader::new(std::fs::File::from(read));
					let mut line = Vec::new();
					while lines
						.read_until(b'\n', &mut line)
						.is_ok_and(|read| read > 0)
					{
						let text = String::from_utf8_lossy(&line).trim_end().replace('\0', "");
						if let Ok(text) = CString::new(text) {
							// SAFETY: both are valid NUL-terminated strings.
							unsafe {
								__android_log_write(priority, c"Zenosyne".as_ptr(), text.as_ptr())
							};
						}
						line.clear();
					}
				});
			if reader.is_ok() {
				// SAFETY: `write` is open; `dup2` atomically replaces `target`,
				// and dropping `write` afterwards leaves that copy open.
				unsafe { libc::dup2(write.as_raw_fd(), target) };
			}
		}
	});
}

/// Point the shared data layer at the app's private internal storage.
fn prepare_android_storage() -> Option<std::path::PathBuf> {
	let (files, cache) = android_storage_dirs()?;

	let config = files.join("config");
	let data = files.join("data");
	let state = files.join("state");
	for directory in [&config, &data, &state, &cache] {
		let _ = std::fs::create_dir_all(directory);
	}

	// SAFETY: this runs before the Dioxus runtime starts any threads.
	unsafe {
		std::env::set_var("HOME", &files);
		std::env::set_var("XDG_CONFIG_HOME", &config);
		std::env::set_var("XDG_DATA_HOME", &data);
		std::env::set_var("XDG_STATE_HOME", &state);
		std::env::set_var("XDG_CACHE_HOME", &cache);
	}
	Some(files)
}

fn android_storage_dirs() -> Option<(std::path::PathBuf, std::path::PathBuf)> {
	use jni::{jni_sig, jni_str, objects::JObject};

	let context = std::panic::catch_unwind(|| ndk_context::android_context()).ok()?;
	let vm = unsafe { jni::JavaVM::from_raw(context.vm().cast()) };
	vm.attach_current_thread(|env| -> jni::errors::Result<_> {
		let raw_activity = context.context().cast();
		let activity = unsafe { env.as_cast_raw::<JObject>(&raw_activity) }?;
		let files = env
			.call_method(
				&activity,
				jni_str!("getFilesDir"),
				jni_sig!("()Ljava/io/File;"),
				&[],
			)?
			.l()?;
		let cache = env
			.call_method(
				&activity,
				jni_str!("getCacheDir"),
				jni_sig!("()Ljava/io/File;"),
				&[],
			)?
			.l()?;
		let files = java_file_path(env, &files)?;
		let cache = java_file_path(env, &cache)?;
		Ok((files, cache))
	})
	.ok()
}

fn java_file_path(
	env: &mut jni::Env<'_>,
	file: &jni::objects::JObject<'_>,
) -> jni::errors::Result<std::path::PathBuf> {
	use jni::{jni_sig, jni_str, objects::JString};

	let path = env
		.call_method(
			file,
			jni_str!("getAbsolutePath"),
			jni_sig!("()Ljava/lang/String;"),
			&[],
		)?
		.l()?;
	let path = JString::cast_local(env, path)?;
	Ok(std::path::PathBuf::from(path.try_to_string(env)?))
}
