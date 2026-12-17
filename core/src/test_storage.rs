//! Process-wide storage for Rust test harnesses and the apps they start.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{
	OnceLock,
	atomic::{AtomicBool, Ordering},
};

const ENV: &str = "ZENOSYNE_TEST_STORAGE";
const MARKER: &str = ".zenosyne-test-storage";

static HARNESS: AtomicBool = AtomicBool::new(false);
static ROOT: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Called before libtest starts any threads. Defer filesystem and environment
/// access until the first lookup, when the Rust runtime is available.
#[doc(hidden)]
pub extern "C" fn mark_harness() {
	HARNESS.store(true, Ordering::Relaxed);
}

/// Selects test storage before the standard Rust test harness starts, even
/// when core is linked as a normal dependency or the test binary is moved.
#[macro_export]
macro_rules! init_test_storage {
	() => {
		#[cfg(test)]
		#[used]
		// SAFETY: these platform startup tables contain extern "C" function
		// pointers. The callback only sets a flag and cannot unwind.
		#[cfg_attr(
			all(unix, not(target_vendor = "apple")),
			unsafe(link_section = ".init_array")
		)]
		#[cfg_attr(
			target_vendor = "apple",
			unsafe(link_section = "__DATA,__mod_init_func")
		)]
		#[cfg_attr(windows, unsafe(link_section = ".CRT$XCU"))]
		static ZENOSYNE_TEST_HARNESS: extern "C" fn() = $crate::test_storage::mark_harness;
	};
}

pub(crate) fn root() -> Option<&'static Path> {
	ROOT.get_or_init(|| {
		if let Some(path) = std::env::var_os(ENV).map(PathBuf::from) {
			assert!(
				path.is_absolute() && path.join(MARKER).is_file() && path.join("runtime").is_dir(),
				"{ENV} must point to storage initialized by the test harness"
			);
			return Some(path);
		}
		if !HARNESS.load(Ordering::Relaxed) {
			return None;
		}
		let directory = tempfile::Builder::new()
			.prefix("zenosyne-test-")
			.tempdir()
			.expect("tests need a scratch directory instead of the real data");
		let root = directory
			.path()
			.canonicalize()
			.expect("cannot resolve test storage");
		let mut runtime = std::fs::DirBuilder::new();
		#[cfg(unix)]
		{
			use std::os::unix::fs::DirBuilderExt;
			runtime.mode(0o700);
		}
		runtime
			.create(root.join("runtime"))
			.expect("cannot create a private test runtime");
		std::fs::File::create(root.join(MARKER)).expect("cannot mark test storage");
		// Test workers can outlive individual cases. Suite runners can reclaim
		// this directory by owning TMPDIR until the test processes have exited.
		let _ = directory.keep();
		Some(root)
	})
	.as_deref()
}

/// The private socket directory for an isolated process.
pub fn runtime_dir() -> Option<PathBuf> {
	Some(root()?.join("runtime"))
}

/// Passes the harness's storage and private IPC namespace to a child app.
/// In a normal launch the command inherits the regular environment.
pub fn inherit(command: &mut Command) -> &mut Command {
	if let Some(root) = root() {
		command
			.env(ENV, root)
			.env("XDG_RUNTIME_DIR", root.join("runtime"));
	}
	command
}
