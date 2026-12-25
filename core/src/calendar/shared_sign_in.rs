//! The Google sign-in, shared between devices.
//!
//! Every device should use one Google account: the time blocks, the tasks
//! and the Zenosyne calendar belong to it. The synced settings name it, in
//! the clear, since the calendar list beside it already does. A device signed
//! in to another account is not switched over, since that may be on purpose:
//! it is warned instead (see [`observe`]).
//!
//! A device with the encryption password also shares that account's refresh
//! token, sealed with the password (see [`crate::sealed`]). A device with the
//! same password and no sign-in of its own takes it up, so each person signs
//! in once, and a device whose own grant Google dropped takes up a newer one
//! for the same account. Access tokens stay on each device.

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::Calendar;
use super::oauth::{self, Tokens};
use crate::config::Config;
use crate::sealed::{self, Reveal};
use crate::secrets::keys::GOOGLE_SIGNED_OUT;

/// The settings row [`crate::config::CalendarSettings::google_sign_in`] is
/// stored in: the sealed sign-in.
pub(crate) const ROW: &str = "calendar.google_sign_in";
/// The row of [`crate::config::CalendarSettings::google_account`]: the
/// account every device should use.
const ACCOUNT_ROW: &str = "calendar.google_account";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SignIn {
	/// The account's address: its primary calendar's ID.
	account: String,
	refresh_token: String,
}

/// The sealed sign-in, as far as this device can tell.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Sealed {
	/// No device has shared one.
	Empty,
	/// Shared, but this device has no password, or another one.
	Locked,
	Open(SignIn),
}

/// What to write to the shared settings: the account every device should use
/// and, when this device can seal it, the refresh token for it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Share {
	account: String,
	refresh_token: Option<String>,
}

/// Where a device keeps what this reads and writes. Tests use their own.
struct Device<'a> {
	database: &'a Path,
	secrets: &'a Path,
}

impl Device<'_> {
	fn with<T>(run: impl FnOnce(&Device) -> T) -> Option<T> {
		let database = crate::task_db::path()?;
		let secrets = crate::secrets::path()?;
		Some(run(&Device {
			database: &database,
			secrets: &secrets,
		}))
	}

	fn password(&self) -> Option<String> {
		sealed::read_password(self.secrets).unwrap_or_else(|error| {
			log::warn!("could not read the encryption password: {error}");
			None
		})
	}

	fn row(&self, key: &str) -> String {
		match crate::settings::shared_value(self.database, key) {
			Ok(value) => value
				.as_ref()
				.and_then(serde_json::Value::as_str)
				.unwrap_or_default()
				.trim()
				.to_owned(),
			Err(error) => {
				log::warn!("could not read {key}: {error}");
				String::new()
			}
		}
	}

	/// The account every device should use, once one has said.
	fn main_account(&self) -> Option<String> {
		Some(self.row(ACCOUNT_ROW)).filter(|account| !account.is_empty())
	}

	fn sealed(&self) -> Sealed {
		let stored = self.row(ROW);
		// Only ever written sealed: anything else was not written by the app.
		if !sealed::is_sealed(&stored) {
			return Sealed::Empty;
		}
		match sealed::reveal_with(&stored, self.password().as_deref()) {
			Reveal::Open(plain) => serde_json::from_str(&plain).map_or(Sealed::Empty, Sealed::Open),
			Reveal::Locked => Sealed::Locked,
			Reveal::Empty => Sealed::Empty,
		}
	}

	/// Whether this device may seal a refresh token over what is stored: it
	/// has a password, and what is there is not another password's.
	fn can_seal(&self) -> bool {
		self.password().is_some() && self.sealed() != Sealed::Locked
	}

	fn share(&self, share: &Share) -> io::Result<()> {
		let sealed = match (&share.refresh_token, self.password()) {
			(Some(refresh_token), Some(password)) => {
				let plain = serde_json::to_string(&SignIn {
					account: share.account.clone(),
					refresh_token: refresh_token.clone(),
				})
				.map_err(io::Error::other)?;
				Some(sealed::seal(&plain, &password)?)
			}
			_ => None,
		};
		crate::settings::update(self.database, |config: &mut Config| {
			config.calendar.google_account = share.account.clone();
			if let Some(sealed) = sealed {
				config.calendar.google_sign_in = sealed;
			}
		})
	}

	fn signed_out(&self) -> bool {
		crate::secrets::read::<bool>(self.secrets, GOOGLE_SIGNED_OUT)
			.ok()
			.flatten()
			.unwrap_or(false)
	}

	fn set_signed_out(&self, signed_out: bool) -> io::Result<()> {
		if signed_out {
			crate::secrets::write(self.secrets, GOOGLE_SIGNED_OUT, &true)
		} else {
			crate::secrets::remove(self.secrets, GOOGLE_SIGNED_OUT)
		}
	}

	/// The sealed sign-in for the account every device uses, if this device
	/// can open it.
	fn main_sign_in(&self) -> Option<SignIn> {
		let Sealed::Open(sign_in) = self.sealed() else {
			return None;
		};
		self.main_account()
			.is_none_or(|main| main == sign_in.account)
			.then_some(sign_in)
	}

	/// The shared sign-in, to use on this device when it has none of its own.
	fn adoptable(&self) -> Option<Tokens> {
		if self.signed_out() {
			return None;
		}
		self.main_sign_in().map(tokens)
	}

	/// What to share after this device signed in with `tokens`: unless another
	/// account is the one every device uses, this account, and its token for
	/// the others when this device can seal it and it is new to them.
	fn offered(&self, tokens: &Tokens) -> Option<Share> {
		let account = tokens.account.clone()?;
		let main = self.main_account();
		if main.as_ref().is_some_and(|main| *main != account) {
			return None;
		}
		let seal = self.can_seal()
			&& self.main_sign_in().is_none_or(|shared| {
				shared.account != account || shared.refresh_token != tokens.refresh_token
			});
		(main.is_none() || seal).then(|| Share {
			account,
			refresh_token: seal.then(|| tokens.refresh_token.clone()),
		})
	}

	/// What [`observe`] decides, given this device's `local` tokens, its
	/// account and whether that account can see the calendar the devices
	/// write to: what to share, if anything, and the warning, if any.
	fn observed(
		&self,
		local: Option<&Tokens>,
		account: &str,
		owns_app_calendar: bool,
	) -> (Option<Share>, Option<String>) {
		let seal = |device: &Self| {
			local
				.filter(|_| device.can_seal() && device.main_sign_in().is_none())
				.map(|tokens| tokens.refresh_token.clone())
		};
		match self.main_account() {
			Some(main) if main != account => (
				None,
				Some(format!(
					"This device is signed in to Google as {account}, but your other devices use {main}. Sign in again and choose {main}."
				)),
			),
			// The same account: share its token if none is yet.
			Some(_) => (
				seal(self).map(|refresh_token| Share {
					account: account.to_owned(),
					refresh_token: Some(refresh_token),
				}),
				None,
			),
			// The first account named is the one the shared calendar belongs
			// to, not whichever device syncs first.
			None if owns_app_calendar => (
				Some(Share {
					account: account.to_owned(),
					refresh_token: seal(self),
				}),
				None,
			),
			None => (None, None),
		}
	}
}

fn tokens(shared: SignIn) -> Tokens {
	Tokens {
		access_token: String::new(),
		refresh_token: shared.refresh_token,
		// Refreshed on first use.
		expires_at: 0,
		account: Some(shared.account),
	}
}

/// Takes up the shared sign-in on a device without one of its own, and keeps
/// it as this device's. `None` when there is none it can open, or when Google
/// was disconnected here.
pub fn adopt() -> Option<Tokens> {
	let tokens = Device::with(|device| device.adoptable()).flatten()?;
	if let Err(error) = oauth::save_tokens(&tokens) {
		log::warn!("could not keep the shared Google sign-in: {error}");
	}
	Some(tokens)
}

/// The shared sign-in to try once Google has dropped `dead`: newer, and for
/// the same account, or for an account not yet known.
pub fn replacement(dead: &Tokens) -> Option<Tokens> {
	let shared = Device::with(|device| device.main_sign_in()).flatten()?;
	let same_account = dead
		.account
		.as_ref()
		.is_none_or(|account| *account == shared.account);
	(same_account && shared.refresh_token != dead.refresh_token).then(|| tokens(shared))
}

/// After signing in on this device: it takes up shared sign-ins again, and
/// shares this one, unless the devices use another account.
pub fn signed_in(tokens: &Tokens) {
	Device::with(|device| {
		if let Err(error) = device.set_signed_out(false) {
			log::warn!("could not record the Google sign-in: {error}");
		}
		if let Some(share) = device.offered(tokens)
			&& let Err(error) = device.share(&share)
		{
			log::warn!("could not share the Google sign-in: {error}");
		}
	});
}

/// After disconnecting Google on this device: it stops taking up the shared
/// sign-in, which the other devices keep, until it signs in again.
pub fn signed_out() {
	Device::with(|device| {
		if let Err(error) = device.set_signed_out(true) {
			log::warn!("could not record that Google was disconnected: {error}");
		}
	});
}

/// The address of the account `access_token` is for: its primary calendar's
/// ID, as a sync sees it.
pub fn account_of(access_token: &str) -> Option<String> {
	let url = "https://www.googleapis.com/calendar/v3/calendars/primary";
	match super::scheduled::request("GET", url, access_token, None) {
		Ok(calendar) => calendar["id"].as_str().map(str::to_owned),
		Err(error) => {
			log::warn!(
				"could not tell which Google account signed in: {}",
				error.message
			);
			None
		}
	}
}

/// Looks at the account a sync is talking to, by its `calendars`, against
/// the one every device should use. Says, as a warning to show, when that is
/// another account. When none is named yet, and this account can see
/// `app_calendar`, the calendar the devices write to, names this one. Shares
/// this device's sign-in when it can and none is shared. Also records the
/// account with this device's tokens.
pub fn observe(calendars: &[Calendar], app_calendar: Option<&str>) -> Option<String> {
	let account = calendars
		.iter()
		.find(|calendar| calendar.primary)?
		.id
		.clone();
	let local = {
		// Not to save over a refresh happening meanwhile.
		let _refreshing = super::client::lock_refresh();
		let mut local = oauth::load_local_tokens();
		if let Some(tokens) = local.as_mut()
			&& tokens.account.as_deref() != Some(account.as_str())
		{
			tokens.account = Some(account.clone());
			if let Err(error) = oauth::save_tokens(tokens) {
				log::warn!("could not record the Google account: {error}");
			}
		}
		local
	};
	let owns_app_calendar =
		app_calendar.is_none_or(|id| calendars.iter().any(|calendar| calendar.id == id));
	Device::with(|device| {
		let (share, warning) = device.observed(local.as_ref(), &account, owns_app_calendar);
		if let Some(share) = share
			&& let Err(error) = device.share(&share)
		{
			log::warn!("could not share the Google sign-in: {error}");
		}
		warning
	})
	.flatten()
}

#[cfg(test)]
mod tests {
	use super::*;

	struct Phone {
		_directory: tempfile::TempDir,
		database: std::path::PathBuf,
		secrets: std::path::PathBuf,
	}

	impl Phone {
		fn new(password: Option<&str>) -> Self {
			let directory = tempfile::tempdir().unwrap();
			let phone = Self {
				database: directory.path().join("zenosyne.sqlite3"),
				secrets: directory.path().join("secrets.json"),
				_directory: directory,
			};
			if let Some(password) = password {
				crate::secrets::write(
					&phone.secrets,
					crate::secrets::keys::TOKEN_PASSWORD,
					password,
				)
				.unwrap();
			}
			phone
		}

		fn device(&self) -> Device<'_> {
			Device {
				database: &self.database,
				secrets: &self.secrets,
			}
		}

		/// What database sync brings from `other`.
		fn sync_from(&self, other: &Phone) {
			let (account, sign_in) = (other.device().row(ACCOUNT_ROW), other.device().row(ROW));
			crate::settings::update(&self.database, |config: &mut Config| {
				config.calendar.google_account = account;
				config.calendar.google_sign_in = sign_in;
			})
			.unwrap();
		}

		/// What a sync on this device does, signed in with `local`.
		fn observe(&self, local: &Tokens, owns_app_calendar: bool) -> Option<String> {
			let device = self.device();
			let account = local.account.clone().unwrap();
			let (share, warning) = device.observed(Some(local), &account, owns_app_calendar);
			if let Some(share) = share {
				device.share(&share).unwrap();
			}
			warning
		}
	}

	fn signed_in_as(account: &str, refresh_token: &str) -> Tokens {
		Tokens {
			access_token: "access".into(),
			refresh_token: refresh_token.into(),
			expires_at: 1,
			account: Some(account.into()),
		}
	}

	fn share(account: &str, refresh_token: Option<&str>) -> Share {
		Share {
			account: account.into(),
			refresh_token: refresh_token.map(Into::into),
		}
	}

	#[test]
	fn a_sign_in_is_shared_sealed_and_taken_up_with_the_same_password() {
		let desktop = Phone::new(Some("pw"));
		let offered = desktop
			.device()
			.offered(&signed_in_as("me@gmail.com", "refresh-token"))
			.unwrap();
		assert_eq!(offered, share("me@gmail.com", Some("refresh-token")));
		desktop.device().share(&offered).unwrap();
		let stored = desktop.device().row(ROW);
		assert!(sealed::is_sealed(&stored));
		assert!(!stored.contains("refresh-token"));
		assert_eq!(
			desktop.device().main_account().as_deref(),
			Some("me@gmail.com")
		);

		let phone = Phone::new(Some("pw"));
		phone.sync_from(&desktop);
		let adopted = phone.device().adoptable().unwrap();
		assert_eq!(adopted.refresh_token, "refresh-token");
		assert_eq!(adopted.account.as_deref(), Some("me@gmail.com"));
		assert!(!adopted.access_valid());

		for locked in [Phone::new(None), Phone::new(Some("other"))] {
			locked.sync_from(&desktop);
			assert_eq!(locked.device().adoptable(), None);
		}
	}

	#[test]
	fn without_a_password_only_the_account_is_shared() {
		let phone = Phone::new(None);
		let offered = phone
			.device()
			.offered(&signed_in_as("me@gmail.com", "r1"))
			.unwrap();
		assert_eq!(offered, share("me@gmail.com", None));
		phone.device().share(&offered).unwrap();
		assert_eq!(
			phone.device().main_account().as_deref(),
			Some("me@gmail.com")
		);
		assert_eq!(phone.device().sealed(), Sealed::Empty);
		// Nothing new to say the next time.
		assert_eq!(
			phone.device().offered(&signed_in_as("me@gmail.com", "r1")),
			None
		);
	}

	#[test]
	fn a_disconnected_device_does_not_take_up_the_shared_sign_in() {
		let phone = Phone::new(Some("pw"));
		phone
			.device()
			.share(&share("me@gmail.com", Some("r1")))
			.unwrap();
		phone.device().set_signed_out(true).unwrap();
		assert_eq!(phone.device().adoptable(), None);
		phone.device().set_signed_out(false).unwrap();
		assert!(phone.device().adoptable().is_some());
	}

	#[test]
	fn signing_in_to_another_account_keeps_the_shared_one() {
		let phone = Phone::new(Some("pw"));
		let device = phone.device();
		device.share(&share("me@gmail.com", Some("r1"))).unwrap();
		assert_eq!(device.offered(&signed_in_as("me@school.edu", "r2")), None);
		assert_eq!(device.offered(&signed_in_as("me@gmail.com", "r1")), None);
		assert_eq!(
			device.offered(&signed_in_as("me@gmail.com", "r3")),
			Some(share("me@gmail.com", Some("r3")))
		);
		// The account is only known once Google is asked.
		let mut unknown = signed_in_as("", "r4");
		unknown.account = None;
		assert_eq!(device.offered(&unknown), None);
	}

	#[test]
	fn a_device_on_another_account_is_warned_even_without_the_password() {
		let desktop = Phone::new(Some("pw"));
		assert_eq!(
			desktop.observe(&signed_in_as("me@gmail.com", "r1"), true),
			None
		);
		for phone in [Phone::new(Some("pw")), Phone::new(None)] {
			phone.sync_from(&desktop);
			let warning = phone
				.observe(&signed_in_as("me@school.edu", "r2"), false)
				.unwrap();
			assert!(warning.contains("as me@school.edu"), "{warning}");
			assert!(warning.contains("choose me@gmail.com"), "{warning}");
			// The warning shares nothing.
			assert_eq!(
				phone.device().main_account().as_deref(),
				Some("me@gmail.com")
			);
			assert_eq!(
				phone.observe(&signed_in_as("me@gmail.com", "r3"), true),
				None
			);
		}
	}

	#[test]
	fn the_account_named_first_is_the_one_with_the_shared_calendar() {
		let phone = Phone::new(Some("pw"));
		assert_eq!(
			phone.observe(&signed_in_as("me@school.edu", "r2"), false),
			None
		);
		assert_eq!(phone.device().main_account(), None);
		assert_eq!(
			phone.observe(&signed_in_as("me@gmail.com", "r1"), true),
			None
		);
		assert_eq!(
			phone.device().main_account().as_deref(),
			Some("me@gmail.com")
		);
		assert_eq!(
			phone
				.device()
				.adoptable()
				.map(|tokens| tokens.refresh_token),
			Some("r1".to_owned())
		);
	}

	#[test]
	fn a_device_with_the_password_fills_in_the_token_another_could_not_seal() {
		let desktop = Phone::new(None);
		desktop.observe(&signed_in_as("me@gmail.com", "r1"), true);
		let laptop = Phone::new(Some("pw"));
		laptop.sync_from(&desktop);
		assert_eq!(laptop.device().adoptable(), None);
		laptop.observe(&signed_in_as("me@gmail.com", "r2"), true);
		assert_eq!(
			laptop
				.device()
				.adoptable()
				.map(|tokens| tokens.refresh_token),
			Some("r2".to_owned())
		);
	}

	#[test]
	fn another_passwords_sign_in_is_not_replaced() {
		let desktop = Phone::new(Some("pw"));
		desktop.observe(&signed_in_as("me@gmail.com", "r1"), true);
		let phone = Phone::new(Some("other"));
		phone.sync_from(&desktop);
		let device = phone.device();
		assert_eq!(device.sealed(), Sealed::Locked);
		assert_eq!(device.offered(&signed_in_as("me@gmail.com", "r2")), None);
		assert_eq!(
			phone.observe(&signed_in_as("me@gmail.com", "r2"), true),
			None
		);
		assert_eq!(phone.device().row(ROW), desktop.device().row(ROW));
	}
}
