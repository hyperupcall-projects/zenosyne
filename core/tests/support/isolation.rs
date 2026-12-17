use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct FakeProfile {
	directory: tempfile::TempDir,
}

impl FakeProfile {
	pub fn new() -> Self {
		let directory = tempfile::Builder::new().prefix("zn-").tempdir().unwrap();
		let fixture = Self { directory };
		for subdir in ["home", "config", "data", "cache", "state", "runtime"] {
			fs::create_dir_all(fixture.path().join("profile").join(subdir)).unwrap();
		}
		fs::create_dir(fixture.path().join("scratch")).unwrap();
		for (relative, contents) in [
			(
				"config/zenosyne/config.toml",
				"[appearance]\ntheme = 'Dark'\n",
			),
			("state/zenosyne/secrets.json", r#"{"fixture":"synthetic"}"#),
			("state/timeparagon/secrets.json", r#"{"fixture":"old"}"#),
			("cache/timeslay/legacy.txt", "legacy cache"),
		] {
			let file = fixture.path().join("profile").join(relative);
			fs::create_dir_all(file.parent().unwrap()).unwrap();
			fs::write(file, contents).unwrap();
		}
		for name in ["zenosyne", "timeparagon"] {
			let data = fixture.path().join("profile/data").join(name);
			fs::create_dir(&data).unwrap();
			let db = rusqlite::Connection::open(data.join(format!("{name}.sqlite3"))).unwrap();
			db.execute_batch(
				"CREATE TABLE sentinel (value TEXT); INSERT INTO sentinel VALUES ('synthetic');",
			)
			.unwrap();
		}
		fixture
	}

	pub fn path(&self) -> &Path {
		self.directory.path()
	}

	pub fn command(&self, executable: impl AsRef<Path>) -> Command {
		let profile = self.path().join("profile");
		let mut command = Command::new(executable.as_ref());
		command.env_clear();
		for (key, directory) in [
			("HOME", "home"),
			("XDG_CONFIG_HOME", "config"),
			("XDG_DATA_HOME", "data"),
			("XDG_CACHE_HOME", "cache"),
			("XDG_STATE_HOME", "state"),
			("XDG_RUNTIME_DIR", "runtime"),
		] {
			command.env(key, profile.join(directory));
		}
		command
			.env("TMPDIR", self.path().join("scratch"))
			.env("MESA_SHADER_CACHE_DISABLE", "true")
			.env("HTTPS_PROXY", "http://127.0.0.1:1");
		command
	}

	/// Includes directory entries and file bytes, so it catches imports,
	/// migrations and SQLite sidecars alongside changes to an existing file.
	pub fn snapshot(&self) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
		fn collect(root: &Path, dir: &Path, entries: &mut BTreeMap<PathBuf, Option<Vec<u8>>>) {
			for entry in fs::read_dir(dir).unwrap() {
				let path = entry.unwrap().path();
				let contents = if path.is_dir() {
					collect(root, &path, entries);
					None
				} else {
					Some(fs::read(&path).unwrap())
				};
				entries.insert(path.strip_prefix(root).unwrap().into(), contents);
			}
		}

		let root = self.path().join("profile");
		let mut entries = BTreeMap::new();
		collect(&root, &root, &mut entries);
		entries
	}
}
