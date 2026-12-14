//! The local diagnostics file shared by the app's processes. UI activity
//! lists keep their own short summaries and never read this file.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use log::{Level, LevelFilter, Log, Metadata, Record};
use serde_json::{Value, json};

const FILE_NAME: &str = "zenosyne.log";
static LOGGER: OnceLock<Logger> = OnceLock::new();

struct Logger {
	component: &'static str,
	file: Option<Mutex<File>>,
	console: env_logger::Logger,
}

pub fn path() -> Option<PathBuf> {
	let dirs = crate::config::project_dirs()?;
	Some(
		dirs.state_dir()
			.unwrap_or(dirs.data_local_dir())
			.join(FILE_NAME),
	)
}

/// Start before any background workers so their first messages are recorded.
/// A filesystem failure leaves the console logger available.
pub fn init(component: &'static str) {
	init_at(component, path());
}

#[cfg(target_os = "android")]
pub fn init_android(files_dir: &Path, component: &'static str) {
	init_at(
		component,
		Some(files_dir.join("state/zenosyne").join(FILE_NAME)),
	);
}

fn init_at(component: &'static str, path: Option<PathBuf>) {
	static INITIALIZED: std::sync::Once = std::sync::Once::new();
	INITIALIZED.call_once(|| {
		let console = env_logger::Builder::from_env(
			env_logger::Env::default().default_filter_or("warn,zenosyne=info,Zenosyne=info"),
		)
		.build();
		let file = path.as_deref().and_then(|path| match open(path) {
			Ok(file) => Some(Mutex::new(file)),
			Err(error) => {
				eprintln!(
					"Zenosyne could not open its log at {}: {error}",
					path.display()
				);
				None
			}
		});
		let logger = LOGGER.get_or_init(|| Logger {
			component,
			file,
			console,
		});
		if log::set_logger(logger).is_ok() {
			log::set_max_level(LevelFilter::Info.max(logger.console.filter()));
		}
		let previous = std::panic::take_hook();
		std::panic::set_hook(Box::new(move |panic| {
			diagnostic(
				"panic",
				Level::Error,
				&panic.to_string(),
				|| json!({"backtrace": std::backtrace::Backtrace::force_capture().to_string()}),
			);
			previous(panic);
		}));
		diagnostic("startup", Level::Info, "Process started", || {
			json!({"version": env!("CARGO_PKG_VERSION"), "os": std::env::consts::OS,
				"arch": std::env::consts::ARCH})
		});
	});
}

fn open(path: &Path) -> io::Result<File> {
	if let Some(parent) = path.parent() {
		std::fs::create_dir_all(parent)?;
	}
	let mut options = OpenOptions::new();
	options.create(true).append(true);
	#[cfg(unix)]
	{
		use std::os::unix::fs::OpenOptionsExt;
		options.mode(0o600);
	}
	let file = options.open(path)?;
	crate::fsutil::make_private(path)?;
	Ok(file)
}

/// File-only details. The closure avoids preparing large values if there is
/// no diagnostics file, including in library callers without an app logger.
#[track_caller]
pub fn diagnostic(target: &str, level: Level, message: &str, details: impl FnOnce() -> Value) {
	if let Some(logger) = LOGGER.get()
		&& logger.file.is_some()
	{
		let caller = std::panic::Location::caller();
		logger.append(
			level,
			target,
			message,
			Some(caller.file()),
			Some(caller.line()),
			details(),
		);
	}
}

impl Logger {
	fn persist(&self, metadata: &Metadata<'_>) -> bool {
		self.file.is_some()
			&& (metadata.level() <= Level::Warn
				|| (metadata.level() == Level::Info
					&& (metadata.target().starts_with("zenosyne")
						|| metadata.target().starts_with("Zenosyne"))))
	}

	fn append(
		&self,
		level: Level,
		target: &str,
		message: &str,
		file: Option<&str>,
		line: Option<u32>,
		details: Value,
	) {
		let Some(sink) = &self.file else { return };
		let thread = std::thread::current();
		let record = json!({
			"time": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
			"level": level.as_str(), "target": target, "component": self.component,
			"pid": std::process::id(), "thread": thread.name(), "thread_id": format!("{:?}", thread.id()),
			"message": message, "file": file, "line": line, "details": details
		});
		let file = sink.lock().unwrap_or_else(|error| error.into_inner());
		if let Err(error) = append_record(&file, record) {
			static WARNED: std::sync::Once = std::sync::Once::new();
			WARNED.call_once(|| eprintln!("Zenosyne could not append to its log: {error}"));
		}
	}
}

impl Log for Logger {
	fn enabled(&self, metadata: &Metadata<'_>) -> bool {
		self.persist(metadata) || self.console.enabled(metadata)
	}

	fn log(&self, record: &Record<'_>) {
		if self.persist(record.metadata()) {
			self.append(
				record.level(),
				record.target(),
				&record.args().to_string(),
				record.file(),
				record.line(),
				Value::Null,
			);
		}
		self.console.log(record);
	}

	fn flush(&self) {
		self.console.flush();
	}
}

fn append_record(mut file: &File, record: Value) -> io::Result<()> {
	let mut line = serde_json::to_vec(&record)?;
	line.push(b'\n');
	// The mutex covers threads in this process. The file lock covers the dock,
	// panel, Android widget and any other process using the same log.
	file.lock()?;
	let written = file.write_all(&line);
	let unlocked = file.unlock();
	written.and(unlocked)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn records_append_across_opens_and_keep_multiline_details_in_one_record() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("state").join(FILE_NAME);
		let first = json!({"message": "first\nbacktrace"});
		let second = json!({"message": "second"});
		append_record(&open(&path).unwrap(), first.clone()).unwrap();
		append_record(&open(&path).unwrap(), second.clone()).unwrap();
		let content = std::fs::read_to_string(&path).unwrap();
		let records: Vec<Value> = content
			.lines()
			.map(|line| serde_json::from_str(line).unwrap())
			.collect();
		assert_eq!(records, [first, second]);
		#[cfg(unix)]
		{
			use std::os::unix::fs::PermissionsExt;
			assert_eq!(
				std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
				0o600
			);
		}
	}
}
