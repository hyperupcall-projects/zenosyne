//! Gives the keyboard back to the window it came from, for Toggle Focus.
//!
//! A Wayland client can neither see nor activate other applications' windows.
//! KWin can, from a script loaded over D-Bus. When the daemon starts, it loads
//! one that remembers which application windows last had the keyboard, and
//! registers a KWin shortcut, with no key, that gives it back to the latest of
//! them. The daemon presses that shortcut through KGlobalAccel, so nothing has
//! to be passed back out of KWin. The shortcut is listed in System Settings
//! under KWin, where it can be given a key of its own.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::time::Duration;

use anyhow::{Context, Result};
use zbus::proxy::CacheProperties;

const SCRIPT: &str = include_str!("kwin_focus.js");
/// The name KWin knows the loaded script by.
const PLUGIN: &str = "zenosyne-focus";
/// The KWin shortcut the script registers.
const SHORTCUT: &str = "Zenosyne Focus Previous Window";
const SHORTCUT_LABEL: &str = "Zenosyne: Focus Previous Window";
/// How long KWin gets to answer before the shortcut gives up on it.
const TIMEOUT: Duration = Duration::from_secs(2);

#[zbus::proxy(
	interface = "org.kde.kwin.Scripting",
	default_service = "org.kde.KWin",
	default_path = "/Scripting"
)]
trait Scripting {
	#[zbus(name = "loadScript")]
	fn load_script(&self, file_path: &str, plugin_name: &str) -> zbus::Result<i32>;

	#[zbus(name = "unloadScript")]
	fn unload_script(&self, plugin_name: &str) -> zbus::Result<bool>;

	#[zbus(name = "isScriptLoaded")]
	fn is_script_loaded(&self, plugin_name: &str) -> zbus::Result<bool>;

	/// Runs every loaded script that is not running yet. KWin itself calls
	/// it whenever its settings change.
	#[zbus(name = "start")]
	fn start(&self) -> zbus::Result<()>;
}

/// KWin's own shortcuts, which include the ones its scripts register.
#[zbus::proxy(
	interface = "org.kde.kglobalaccel.Component",
	default_service = "org.kde.kglobalaccel",
	default_path = "/component/kwin"
)]
trait KwinShortcuts {
	#[zbus(name = "invokeShortcut")]
	fn invoke_shortcut(&self, name: &str) -> zbus::Result<()>;
}

fn script() -> String {
	SCRIPT
		.replace("__SHORTCUT__", SHORTCUT)
		.replace("__LABEL__", SHORTCUT_LABEL)
}

/// A session-bus connection for talking to KWin.
pub struct Kwin {
	conn: zbus::Connection,
}

impl Kwin {
	pub fn connect() -> Result<Self> {
		let conn = zbus::block_on(
			zbus::connection::Builder::session()
				.method_timeout(TIMEOUT)
				.build(),
		)
		.context("failed to connect to the session bus")?;
		Ok(Self { conn })
	}

	/// Loads the script, replacing any copy an earlier daemon left behind.
	/// It only knows about windows activated from now on, so load it early.
	pub fn install(&self) -> Result<()> {
		zbus::block_on(self.install_async())
	}

	/// Gives the keyboard to the application window that had it last. Loads
	/// the script again first if KWin has lost it, e.g. by restarting.
	pub fn focus_previous(&self) -> Result<()> {
		zbus::block_on(async {
			if !self.scripting().await?.is_script_loaded(PLUGIN).await? {
				log::info!("the KWin focus script is gone; loading it again");
				self.install_async().await?;
			}
			self.shortcuts()
				.await?
				.invoke_shortcut(SHORTCUT)
				.await
				.context("KWin did not take the shortcut")
		})
	}

	async fn install_async(&self) -> Result<()> {
		let path = crate::ipc::path("zenosyne-focus.js");
		std::fs::OpenOptions::new()
			.create(true)
			.truncate(true)
			.write(true)
			.mode(0o600)
			.open(&path)
			.and_then(|mut file| file.write_all(script().as_bytes()))
			.with_context(|| format!("failed to write {}", path.display()))?;
		let path = path
			.to_str()
			.context("the runtime directory is not valid UTF-8")?;

		let scripting = self.scripting().await?;
		scripting
			.unload_script(PLUGIN)
			.await
			.context("KWin scripting is unavailable")?;
		let id = scripting
			.load_script(path, PLUGIN)
			.await
			.context("KWin could not load the focus script")?;
		anyhow::ensure!(id >= 0, "KWin refused the focus script");

		// Each script also has a `run` of its own, at `/Scripting/Script<id>`.
		// But KWin numbers a script by how many are loaded, so once another
		// has been unloaded, ours can share its number with one still
		// running, and `run` would reach that one instead.
		scripting
			.start()
			.await
			.context("KWin could not run the focus script")?;
		log::info!("KWin focus script loaded");
		Ok(())
	}

	async fn scripting(&self) -> Result<ScriptingProxy<'_>> {
		Ok(ScriptingProxy::builder(&self.conn)
			.cache_properties(CacheProperties::No)
			.build()
			.await?)
	}

	async fn shortcuts(&self) -> Result<KwinShortcutsProxy<'_>> {
		Ok(KwinShortcutsProxy::builder(&self.conn)
			.cache_properties(CacheProperties::No)
			.build()
			.await?)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_script_registers_the_shortcut_the_daemon_presses() {
		let script = script();
		assert!(script.contains(&format!(
			"registerShortcut(\"{SHORTCUT}\", \"{SHORTCUT_LABEL}\", \"\""
		)));
		assert!(!script.contains("__"));
	}
}
