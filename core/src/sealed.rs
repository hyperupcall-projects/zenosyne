//! The OpenRouter and Mapbox tokens. They are shared settings, so database
//! sync brings them to every device, and they are stored there encrypted with
//! a password the person chooses when saving one. The password is kept on
//! each device, in `secrets.json`, and is never synced: on a device that has
//! not been given it, the tokens are locked.
//!
//! A sealed value is `sealed1:` and then, in base64, a random salt, a random
//! nonce, and the AES-256-GCM ciphertext with its tag. The key is derived from
//! the password and the salt with PBKDF2-HMAC-SHA256.

use std::collections::HashMap;
use std::io;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::pbkdf2;
use ring::rand::{SecureRandom, SystemRandom};

use crate::config::Config;
use crate::secrets::keys::TOKEN_PASSWORD;

const PREFIX: &str = "sealed1:";
const SALT_LEN: usize = 16;
const ITERATIONS: NonZeroU32 = NonZeroU32::new(600_000).unwrap();
static TOKEN_WRITE: Mutex<()> = Mutex::new(());

pub const PASSWORD_INFO: &str = "This password stays on this device and encrypts your OpenRouter and Mapbox tokens. Enter the same password on each device to unlock synced tokens.";
pub const LOCKED_INFO: &str =
	"Enter the encryption password in Application to unlock the synced token.";

/// A token kept sealed in the shared settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Token {
	OpenRouter,
	Mapbox,
}

impl Token {
	const ALL: [Token; 2] = [Token::OpenRouter, Token::Mapbox];

	/// The settings row it is stored in.
	fn row(self) -> &'static str {
		match self {
			Token::OpenRouter => "openrouter.api_key",
			Token::Mapbox => "travel.api_key",
		}
	}

	fn field(self, config: &mut Config) -> &mut String {
		match self {
			Token::OpenRouter => &mut config.openrouter.api_key,
			Token::Mapbox => &mut config.travel.api_key,
		}
	}

	fn other(self) -> Token {
		match self {
			Token::OpenRouter => Token::Mapbox,
			Token::Mapbox => Token::OpenRouter,
		}
	}
}

/// What a stored token holds, as far as this device can tell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reveal {
	/// No token is saved.
	Empty,
	/// The token, decrypted.
	Open(String),
	/// A token is saved, but this device has no password, or the wrong one.
	Locked,
}

impl Reveal {
	pub fn token(self) -> Option<String> {
		match self {
			Reveal::Open(token) => Some(token),
			Reveal::Empty | Reveal::Locked => None,
		}
	}
}

pub fn is_sealed(stored: &str) -> bool {
	stored.trim().starts_with(PREFIX)
}

fn key(password: &str, salt: &[u8]) -> LessSafeKey {
	let mut bytes = [0u8; 32];
	pbkdf2::derive(
		pbkdf2::PBKDF2_HMAC_SHA256,
		ITERATIONS,
		salt,
		password.as_bytes(),
		&mut bytes,
	);
	LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &bytes).expect("a 32-byte key"))
}

/// Encrypts `plain` with `password`.
pub fn seal(plain: &str, password: &str) -> io::Result<String> {
	let random = SystemRandom::new();
	let mut salt = [0u8; SALT_LEN];
	let mut nonce = [0u8; NONCE_LEN];
	random
		.fill(&mut salt)
		.and_then(|()| random.fill(&mut nonce))
		.map_err(|_| io::Error::other("no random numbers available"))?;
	let mut sealed = plain.as_bytes().to_vec();
	key(password, &salt)
		.seal_in_place_append_tag(
			Nonce::assume_unique_for_key(nonce),
			Aad::from(PREFIX.as_bytes()),
			&mut sealed,
		)
		.map_err(|_| io::Error::other("could not encrypt the token"))?;
	let mut data = salt.to_vec();
	data.extend_from_slice(&nonce);
	data.extend_from_slice(&sealed);
	Ok(format!("{PREFIX}{}", STANDARD.encode(data)))
}

/// Decrypts what [`seal`] made, or `None` if `password` is wrong or `stored`
/// is not sealed.
pub fn open(stored: &str, password: &str) -> Option<String> {
	let data = STANDARD.decode(stored.trim().strip_prefix(PREFIX)?).ok()?;
	if data.len() < SALT_LEN + NONCE_LEN {
		return None;
	}
	let (salt, rest) = data.split_at(SALT_LEN);
	let (nonce, sealed) = rest.split_at(NONCE_LEN);
	let mut buffer = sealed.to_vec();
	let plain = key(password, salt)
		.open_in_place(
			Nonce::try_assume_unique_for_key(nonce).ok()?,
			Aad::from(PREFIX.as_bytes()),
			&mut buffer,
		)
		.ok()?;
	String::from_utf8(plain.to_vec()).ok()
}

/// What `stored` holds, opened with this device's password. Answers are
/// remembered, since deriving the key is slow on purpose, so this can be
/// called while drawing. A value that is not sealed was written by hand or by
/// an older version and is used as it is.
pub fn reveal(stored: &str) -> Reveal {
	reveal_with(stored, password().as_deref())
}

fn reveal_with(stored: &str, password: Option<&str>) -> Reveal {
	let stored = stored.trim();
	if stored.is_empty() {
		return Reveal::Empty;
	}
	if !is_sealed(stored) {
		return Reveal::Open(stored.to_owned());
	}
	let Some(password) = password else {
		return Reveal::Locked;
	};
	static OPENED: OnceLock<Mutex<HashMap<(String, String), Option<String>>>> = OnceLock::new();
	let opened = OPENED.get_or_init(Default::default);
	let cache_key = (stored.to_owned(), password.to_owned());
	if let Some(known) = opened.lock().unwrap().get(&cache_key) {
		return known.clone().map_or(Reveal::Locked, Reveal::Open);
	}
	let plain = open(stored, password);
	let mut opened = opened.lock().unwrap();
	if opened.len() > 16 {
		opened.clear();
	}
	opened.insert(cache_key, plain.clone());
	plain.map_or(Reveal::Locked, Reveal::Open)
}

/// The password this device keeps for the tokens, if it has one.
pub fn password() -> Option<String> {
	read_password(&crate::secrets::path()?).unwrap_or_else(|error| {
		log::warn!("could not read the token password: {error}");
		None
	})
}

fn read_password(secrets: &Path) -> io::Result<Option<String>> {
	crate::secrets::read::<String>(secrets, TOKEN_PASSWORD)
}

fn paths() -> Result<(PathBuf, PathBuf), String> {
	let database = crate::task_db::path().ok_or("Cannot locate the settings database")?;
	let secrets = crate::secrets::path().ok_or("No place to keep the password on this device")?;
	Ok((database, secrets))
}

/// The token as stored, sealed or not.
fn stored(database: &Path, token: Token) -> io::Result<String> {
	Ok(crate::settings::shared_value(database, token.row())?
		.as_ref()
		.and_then(serde_json::Value::as_str)
		.unwrap_or_default()
		.to_owned())
}

/// The saved token, decrypted.
pub fn read(token: Token) -> Reveal {
	let Some(database) = crate::task_db::path() else {
		return Reveal::Empty;
	};
	match stored(&database, token) {
		Ok(stored) => reveal(&stored),
		Err(error) => {
			log::warn!("could not read the {token:?} token: {error}");
			Reveal::Empty
		}
	}
}

/// What a settings page's Save does with what was typed. With a token and a
/// password, saves the token encrypted with the password. With only a
/// password, unlocks the tokens another device saved. With neither, removes
/// the token. Says what it did.
pub fn submit(token: Token, value: &str, password: &str) -> Result<&'static str, String> {
	let _write = TOKEN_WRITE.lock().unwrap();
	let (database, secrets) = paths()?;
	submit_at(&database, &secrets, token, value, password)
}

/// Save or remove one token using the password configured in Application.
pub fn submit_token(token: Token, value: &str) -> Result<&'static str, String> {
	let _write = TOKEN_WRITE.lock().unwrap();
	let (database, secrets) = paths()?;
	submit_token_at(&database, &secrets, token, value)
}

fn submit_token_at(
	database: &Path,
	secrets: &Path,
	token: Token,
	value: &str,
) -> Result<&'static str, String> {
	let value = value.trim();
	if value.is_empty() {
		return submit_at(database, secrets, token, "", "");
	}
	let password = read_password(secrets)
		.map_err(|error| error.to_string())?
		.ok_or("Set the encryption password in Application first.")?;
	let sealed = seal(value, &password).map_err(|error| error.to_string())?;
	crate::settings::update(database, |config: &mut Config| {
		*token.field(config) = sealed
	})
	.map_err(|error| format!("Could not save the token: {error}"))?;
	Ok("Token saved")
}

/// Set the initial password, unlock synced tokens, or change the password
/// already kept on this device.
pub fn submit_password(password: &str) -> Result<&'static str, String> {
	let _write = TOKEN_WRITE.lock().unwrap();
	let (database, secrets) = paths()?;
	submit_password_at(&database, &secrets, password)
}

fn submit_password_at(
	database: &Path,
	secrets: &Path,
	password: &str,
) -> Result<&'static str, String> {
	if password.is_empty() {
		return Err("Enter an encryption password.".into());
	}
	let previous = read_password(secrets).map_err(|error| error.to_string())?;
	let mut password_written = false;
	let result = crate::settings::update(database, |config: &mut Config| {
		let mut resealed = Vec::new();
		let mut unlocked = false;
		let mut locked = false;
		for token in Token::ALL {
			let value = token.field(config);
			if is_sealed(value) && matches!(reveal_with(value, Some(password)), Reveal::Open(_)) {
				unlocked = true;
				continue;
			}
			match reveal_with(value, previous.as_deref()) {
				Reveal::Open(plain) => resealed.push((
					token,
					seal(&plain, password).map_err(|error| error.to_string())?,
				)),
				Reveal::Locked => locked = true,
				Reveal::Empty => {}
			}
		}
		if locked && !unlocked {
			return Err("That password does not open the saved tokens.".into());
		}
		crate::secrets::write(secrets, TOKEN_PASSWORD, password)
			.map_err(|error| format!("Could not keep the password: {error}"))?;
		password_written = true;
		for (token, value) in resealed {
			*token.field(config) = value;
		}
		Ok("Encryption password saved")
	});
	match result {
		Ok(result) => result,
		Err(error) => {
			if password_written {
				let restored = match previous {
					Some(previous) => crate::secrets::write(secrets, TOKEN_PASSWORD, &previous),
					None => crate::secrets::remove(secrets, TOKEN_PASSWORD),
				};
				if let Err(restore_error) = restored {
					return Err(format!(
						"Could not save the encryption password: {error}. Could not restore the previous password: {restore_error}"
					));
				}
			}
			Err(format!("Could not save the encryption password: {error}"))
		}
	}
}

fn submit_at(
	database: &Path,
	secrets: &Path,
	token: Token,
	value: &str,
	password: &str,
) -> Result<&'static str, String> {
	let value = value.trim();
	match (value.is_empty(), password.is_empty()) {
		(true, true) => {
			crate::settings::update(database, |config: &mut Config| token.field(config).clear())
				.map_err(|error| format!("Could not remove the token: {error}"))?;
			Ok("Token removed")
		}
		(true, false) => unlock(database, secrets, password).map(|()| "Unlocked"),
		(false, true) => Err("Enter a password to encrypt the token with.".into()),
		(false, false) => save(database, secrets, token, value, password)
			.map(|()| "Token saved, encrypted")
			.map_err(|error| format!("Could not save the token: {error}")),
	}
}

/// Saves `value` sealed with `password`, and keeps the password on this
/// device. The other token, if this device can open it, is sealed again with
/// the same password, so that one password always opens both.
fn save(
	database: &Path,
	secrets: &Path,
	token: Token,
	value: &str,
	password: &str,
) -> io::Result<()> {
	let old_password = read_password(secrets)?;
	let sealed = seal(value, password)?;
	let other = token.other();
	let other_stored = stored(database, other)?;
	let resealed = match reveal_with(&other_stored, old_password.as_deref()) {
		Reveal::Open(_)
			if is_sealed(&other_stored) && old_password.as_deref() == Some(password) =>
		{
			None
		}
		Reveal::Open(plain) => Some(seal(&plain, password)?),
		Reveal::Empty | Reveal::Locked => None,
	};
	crate::settings::update(database, |config: &mut Config| {
		*token.field(config) = sealed;
		// Unless it changed meanwhile.
		if let Some(resealed) = resealed
			&& *other.field(config) == other_stored
		{
			*other.field(config) = resealed;
		}
	})?;
	crate::secrets::write(secrets, TOKEN_PASSWORD, password)
}

/// Keeps `password` on this device, if it opens a saved token.
fn unlock(database: &Path, secrets: &Path, password: &str) -> Result<(), String> {
	let mut any = false;
	for token in Token::ALL {
		let stored = stored(database, token).map_err(|error| error.to_string())?;
		if !is_sealed(&stored) {
			continue;
		}
		any = true;
		if open(&stored, password).is_some() {
			return crate::secrets::write(secrets, TOKEN_PASSWORD, password)
				.map_err(|error| format!("Could not keep the password: {error}"));
		}
	}
	Err(if any {
		"That password does not open the saved tokens.".into()
	} else {
		"Enter the token to save.".into()
	})
}

#[cfg(test)]
mod tests {
	use super::*;

	struct Device {
		_directory: tempfile::TempDir,
		database: PathBuf,
		secrets: PathBuf,
	}

	impl Device {
		fn new() -> Self {
			let directory = tempfile::tempdir().unwrap();
			Self {
				database: directory.path().join("zenosyne.sqlite3"),
				secrets: directory.path().join("secrets.json"),
				_directory: directory,
			}
		}

		fn submit(
			&self,
			token: Token,
			value: &str,
			password: &str,
		) -> Result<&'static str, String> {
			submit_at(&self.database, &self.secrets, token, value, password)
		}

		fn read(&self, token: Token) -> Reveal {
			let password = read_password(&self.secrets).unwrap();
			reveal_with(&stored(&self.database, token).unwrap(), password.as_deref())
		}
	}

	#[test]
	fn seal_and_open() {
		let sealed = seal("sk-or-1", "hunter2").unwrap();
		assert!(is_sealed(&sealed));
		assert!(!sealed.contains("sk-or-1"));
		assert_ne!(sealed, seal("sk-or-1", "hunter2").unwrap());
		assert_eq!(open(&sealed, "hunter2").as_deref(), Some("sk-or-1"));
		assert_eq!(open(&sealed, "hunter3"), None);
		assert_eq!(open("sk-or-1", "hunter2"), None);
	}

	#[test]
	fn tokens_are_stored_sealed_and_the_password_stays_in_the_secrets_file() {
		let device = Device::new();
		assert_eq!(
			device.submit(Token::OpenRouter, "sk-or-1", ""),
			Err("Enter a password to encrypt the token with.".into())
		);
		device.submit(Token::OpenRouter, " sk-or-1 ", "pw").unwrap();
		let stored = stored(&device.database, Token::OpenRouter).unwrap();
		assert!(is_sealed(&stored));
		assert_eq!(
			device.read(Token::OpenRouter),
			Reveal::Open("sk-or-1".into())
		);
		assert_eq!(
			read_password(&device.secrets).unwrap().as_deref(),
			Some("pw")
		);

		device.submit(Token::OpenRouter, "", "").unwrap();
		assert_eq!(device.read(Token::OpenRouter), Reveal::Empty);
	}

	#[test]
	fn a_new_password_seals_the_other_token_again() {
		let device = Device::new();
		device.submit(Token::Mapbox, "pk.1", "old").unwrap();
		device.submit(Token::OpenRouter, "sk-or-1", "new").unwrap();
		let mapbox = stored(&device.database, Token::Mapbox).unwrap();
		assert_eq!(open(&mapbox, "new").as_deref(), Some("pk.1"));
		assert_eq!(device.read(Token::Mapbox), Reveal::Open("pk.1".into()));
	}

	#[test]
	fn another_device_unlocks_with_the_password() {
		let first = Device::new();
		first.submit(Token::Mapbox, "pk.1", "pw").unwrap();
		// What database sync would bring.
		let second = Device::new();
		let sealed = stored(&first.database, Token::Mapbox).unwrap();
		crate::settings::update(&second.database, |config: &mut Config| {
			config.travel.api_key = sealed;
		})
		.unwrap();

		assert_eq!(second.read(Token::Mapbox), Reveal::Locked);
		assert_eq!(
			second.submit(Token::OpenRouter, "", "wrong"),
			Err("That password does not open the saved tokens.".into())
		);
		assert_eq!(second.read(Token::Mapbox), Reveal::Locked);
		assert_eq!(second.submit(Token::OpenRouter, "", "pw"), Ok("Unlocked"));
		assert_eq!(second.read(Token::Mapbox), Reveal::Open("pk.1".into()));
	}

	#[test]
	fn application_password_sets_unlocks_and_rotates_both_tokens() {
		let first = Device::new();
		let second = Device::new();
		let change = |device: &Device, password| {
			submit_password_at(&device.database, &device.secrets, password)
		};
		assert!(
			submit_token_at(&first.database, &first.secrets, Token::OpenRouter, "sk-or").is_err()
		);
		change(&first, "initial").unwrap();
		for (token, value) in [(Token::OpenRouter, "sk-or"), (Token::Mapbox, "pk.map")] {
			submit_token_at(&first.database, &first.secrets, token, value).unwrap();
			let sealed = stored(&first.database, token).unwrap();
			crate::settings::update(&second.database, |config: &mut Config| {
				*token.field(config) = sealed
			})
			.unwrap();
			assert_eq!(second.read(token), Reveal::Locked);
		}
		assert!(change(&second, "wrong").is_err());
		change(&second, "initial").unwrap();
		change(&second, "new").unwrap();
		assert_eq!(second.read(Token::OpenRouter), Reveal::Open("sk-or".into()));
		assert_eq!(second.read(Token::Mapbox), Reveal::Open("pk.map".into()));
		assert!(open(&stored(&second.database, Token::Mapbox).unwrap(), "initial").is_none());
	}
}
