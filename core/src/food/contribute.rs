//! Giving nutrition facts to Open Food Facts, for a product it has none of.
//!
//! It takes contributions only from people with an account. Signing in sends the
//! password once and keeps the session that comes back, so the password is
//! never stored. The session is in `secrets.json`, on this device only, and
//! signing out ends it on the server too.
//!
//! What is sent becomes public for good, so it is as little as possible: a
//! picture without what the camera wrote into it, such as the place
//! ([`prepared`]), and the values the person checked. Those only fill gaps.
//! Nothing that somebody else entered is replaced ([`gaps`]).

use std::fmt;
use std::path::PathBuf;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::http::{Answer, Failure, post};
use super::item::Food;
use super::nutrients::{Nutrient, number, trimmed};
use super::open_food_facts::{NAME, Servers, record};
use super::{barcode, picture};
use crate::calendar::oauth;
use crate::secrets::{self, keys::OPEN_FOOD_FACTS_SESSION};

pub const SIGN_UP_URL: &str = "https://world.openfoodfacts.org/cgi/user.pl";
pub const FORGOT_URL: &str = "https://world.openfoodfacts.org/cgi/reset_password.pl";
pub const TERMS_URL: &str = "https://world.openfoodfacts.org/terms-of-use";

const FORM: &str = "application/x-www-form-urlencoded";
/// The longest side of a picture that is sent: enough for the small print.
const LONGEST: u32 = 3000;
const QUALITY: u8 = 90;
/// Open Food Facts refuses a picture that is smaller than this both ways.
const LEAST: (u32, u32) = (640, 160);

/// The languages a label can be in, by their codes there. The same as
/// [`super::label`] reads.
pub const LANGUAGES: [(&str, &str); 16] = [
	("cs", "Čeština"),
	("da", "Dansk"),
	("de", "Deutsch"),
	("en", "English"),
	("es", "Español"),
	("fr", "Français"),
	("it", "Italiano"),
	("hu", "Magyar"),
	("nl", "Nederlands"),
	("nb", "Norsk"),
	("pl", "Polski"),
	("pt", "Português"),
	("ro", "Română"),
	("sk", "Slovenčina"),
	("fi", "Suomi"),
	("sv", "Svenska"),
];

/// The language of [`LANGUAGES`] in a tag such as `de-AT`, or English.
pub fn language(tag: &str) -> &'static str {
	let code = tag
		.split(['-', '_'])
		.next()
		.unwrap_or_default()
		.to_lowercase();
	let code = if code == "no" || code == "nn" {
		"nb"
	} else {
		&code
	};
	LANGUAGES
		.iter()
		.find(|(known, _)| *known == code)
		.map_or("en", |(known, _)| known)
}

/// Why nothing, or not everything, was sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
	/// The person has to sign in, for the first time or again.
	SignedOut,
	/// Anything else, in words.
	Other(String),
}

impl From<Failure> for Problem {
	fn from(failure: Failure) -> Self {
		Self::Other(match failure {
			// There is no key here.
			Failure::Status(status @ (401 | 403)) => {
				format!("{NAME} refused this (HTTP {status}).")
			}
			failure => failure.message(NAME),
		})
	}
}

/// A sign-in, which says nothing of itself in a log.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Session {
	user: String,
	/// The session's cookie, as `session=…`.
	cookie: String,
}

impl fmt::Debug for Session {
	fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
		formatter.write_str("Session")
	}
}

/// The account at Open Food Facts that this device is signed in to.
#[derive(Debug, Clone, Default)]
pub struct Account {
	/// The file with the sign-in, if not this device's own.
	path: Option<PathBuf>,
}

impl Account {
	/// The one kept in this file, for tests.
	pub fn at(path: impl Into<PathBuf>) -> Self {
		Self {
			path: Some(path.into()),
		}
	}

	fn path(&self) -> Result<PathBuf, String> {
		self.path
			.clone()
			.or_else(secrets::path)
			.ok_or_else(|| "There is nowhere to keep a sign-in.".into())
	}

	fn session(&self) -> Result<Option<Session>, String> {
		secrets::read(&self.path()?, OPEN_FOOD_FACTS_SESSION)
			.map_err(|error| format!("Could not read the sign-in: {error}"))
	}

	fn forget(&self) -> Result<(), String> {
		secrets::remove(&self.path()?, OPEN_FOOD_FACTS_SESSION)
			.map_err(|error| format!("Could not remove the sign-in: {error}"))
	}

	/// The name of the account, when signed in.
	pub fn user(&self) -> Result<Option<String>, String> {
		Ok(self.session()?.map(|session| session.user))
	}

	/// Signs in, and returns the account's name. The password is not kept.
	pub fn sign_in(&self, servers: &Servers, user: &str, password: &str) -> Result<String, String> {
		let user = user.trim();
		if user.is_empty() || password.is_empty() {
			return Err("Enter your username and password.".into());
		}
		// Before the password goes anywhere.
		let path = self.path()?;
		let form = oauth::form(&[("body", "1"), ("user_id", user), ("password", password)]);
		let answer = post(&auth(servers), FORM, None, form.into_bytes())
			.map_err(|failure| failure.message(NAME))?;
		let Some(name) = signed_in(&answer)? else {
			return Err(format!("{NAME} did not accept this username and password."));
		};
		let cookie = answer
			.cookies
			.iter()
			.rev()
			.find(|cookie| {
				cookie
					.strip_prefix("session=")
					.is_some_and(|value| !value.is_empty())
			})
			.ok_or_else(|| format!("{NAME} did not keep the sign-in. Try again later."))?;
		let session = Session {
			user: name.unwrap_or_else(|| user.to_owned()),
			cookie: cookie.clone(),
		};
		secrets::write(&path, OPEN_FOOD_FACTS_SESSION, &session)
			.map_err(|error| format!("Could not keep the sign-in: {error}"))?;
		Ok(session.user)
	}

	/// Forgets the sign-in here, and ends it on the server if that can be
	/// reached.
	pub fn sign_out(&self, servers: &Servers) -> Result<(), String> {
		let session = self.session();
		self.forget()?;
		if let Ok(Some(session)) = session {
			let url = format!("{}/cgi/session.pl", servers.products);
			let form = oauth::form(&[("length", "logout")]);
			if post(&url, FORM, Some(&session.cookie), form.into_bytes()).is_err() {
				log::warn!("could not end the session at {NAME}");
			}
		}
		Ok(())
	}

	/// The session, once the server has confirmed it. With one that has ended,
	/// a contribution might be taken as anonymous.
	fn confirmed(&self, servers: &Servers) -> Result<Session, Problem> {
		let session = self
			.session()
			.map_err(Problem::Other)?
			.ok_or(Problem::SignedOut)?;
		let form = oauth::form(&[("body", "1")]);
		let answer = post(
			&auth(servers),
			FORM,
			Some(&session.cookie),
			form.into_bytes(),
		)?;
		if signed_in(&answer).map_err(Problem::Other)?.is_none() {
			self.forget().map_err(Problem::Other)?;
			return Err(Problem::SignedOut);
		}
		Ok(session)
	}
}

fn auth(servers: &Servers) -> String {
	format!("{}/cgi/auth.pl", servers.products)
}

/// Whether the server knows who asked, and the name it has for them. It refuses
/// with a 403 or a 200, but always says so in its answer.
fn signed_in(answer: &Answer) -> Result<Option<Option<String>>, String> {
	let said = answer
		.json()
		.filter(|_| matches!(answer.status, 200 | 403))
		.and_then(|said| Some((number(&said["status"])?, said)));
	match said {
		Some((1.0, said)) => Ok(Some(
			said["user_id"]
				.as_str()
				.filter(|name| !name.is_empty())
				.map(str::to_owned),
		)),
		Some(_) => Ok(None),
		None => Err(Failure::Status(answer.status)
			.message(NAME)
			.replace("did not accept the key", "refused the sign-in")),
	}
}

/// A picture as it is sent: upright, no larger than needed, and with nothing in
/// the file but the picture. Cameras also write down the place, the time and the
/// device.
pub fn prepared(bytes: &[u8]) -> Result<Vec<u8>, String> {
	let mut picture = picture::opened(bytes)?;
	if picture.width() < LEAST.0 && picture.height() < LEAST.1 {
		return Err(format!(
			"This picture is too small for {NAME}. It needs {} × {} pixels.",
			LEAST.0, LEAST.1
		));
	}
	if picture.width().max(picture.height()) > LONGEST {
		picture = picture.resize(LONGEST, LONGEST, FilterType::Triangle);
	}
	let mut file = Vec::new();
	JpegEncoder::new_with_quality(&mut file, QUALITY)
		.encode_image(&picture.into_rgb8())
		.map_err(|error| error.to_string())?;
	Ok(file)
}

/// Something to give to Open Food Facts.
#[derive(Debug, Clone, PartialEq)]
pub struct Contribution {
	pub code: String,
	/// The code of the label's language, one of [`LANGUAGES`].
	pub language: &'static str,
	/// The nutrition facts on the package, from [`prepared`].
	pub picture: Vec<u8>,
	/// The food with the values the person checked, if those go along.
	pub values: Option<Food>,
}

/// Whether a food's values can be given away: they are for a known amount, and
/// can all be true.
pub fn has_values(food: &Food) -> bool {
	!food.unweighed && food.per_100.kcal.is_some() && food.per_100.is_consistent()
}

/// Sends a contribution. Doing it again after only part of it arrived is fine.
pub fn send(servers: &Servers, account: &Account, what: &Contribution) -> Result<(), Problem> {
	if !barcode::is_valid(&what.code) {
		return Err(Problem::Other("The product needs its barcode.".into()));
	}
	let session = account.confirmed(servers)?;
	// Before the picture, which adds a product that is not there yet.
	let values = match what.values.as_ref().filter(|food| has_values(food)) {
		Some(food) => {
			let asked = format!(
				"code,product_name,product_name_{},brands,serving_size,nutrition_data_per,nutriments",
				what.language
			);
			let known = record(servers, &what.code, &asked)?;
			gaps(known.as_ref(), food, what.language)
		}
		None => Vec::new(),
	};
	send_picture(servers, &session, what)?;
	if values.is_empty() {
		return Ok(());
	}
	send_values(servers, &session, what, values).map_err(|problem| match problem {
		Problem::Other(problem) => Problem::Other(format!(
			"The picture was sent, but not the values. {problem}"
		)),
		problem => problem,
	})
}

/// Who is asking, for the moderators. The account already says who the person
/// is, so there is no ID of the device.
const APP: [(&str, &str); 2] = [
	("app_name", "Zenosyne"),
	("app_version", env!("CARGO_PKG_VERSION")),
];

fn send_picture(servers: &Servers, session: &Session, what: &Contribution) -> Result<(), Problem> {
	let field = format!("nutrition_{}", what.language);
	let boundary = format!(
		"zenosyne-{}",
		oauth::random_token(16).map_err(Problem::Other)?
	);
	let mut body = Vec::with_capacity(what.picture.len() + 1024);
	let parts = [
		("code", what.code.as_str()),
		("imagefield", &field),
		("lc", what.language),
	];
	for (name, value) in parts.into_iter().chain(APP) {
		body.extend_from_slice(
			format!(
				"--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
			)
			.as_bytes(),
		);
	}
	body.extend_from_slice(
		format!("--{boundary}\r\nContent-Disposition: form-data; name=\"imgupload_{field}\"; filename=\"nutrition.jpg\"\r\nContent-Type: image/jpeg\r\n\r\n")
			.as_bytes(),
	);
	body.extend_from_slice(&what.picture);
	body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
	let answer = post(
		&format!("{}/cgi/product_image_upload.pl", servers.products),
		&format!("multipart/form-data; boundary={boundary}"),
		Some(&session.cookie),
		body,
	)?;
	let said = accepted(&answer)?;
	// A picture that is there already comes with its number, or with -3.
	let is_there = number(&said["imgid"]).is_some_and(|id| id > 0.0 || id == -3.0);
	if said["status"].as_str() == Some("status ok") || is_there {
		return Ok(());
	}
	Err(refused(&said["error"]))
}

fn send_values(
	servers: &Servers,
	session: &Session,
	what: &Contribution,
	values: Vec<(String, String)>,
) -> Result<(), Problem> {
	let mut fields = vec![("code", what.code.as_str()), ("lc", what.language)];
	fields.extend(APP);
	fields.push(("comment", "Nutrition facts from the package"));
	fields.extend(
		values
			.iter()
			.map(|(name, value)| (name.as_str(), value.as_str())),
	);
	let answer = post(
		&format!("{}/cgi/product_jqm2.pl", servers.products),
		FORM,
		Some(&session.cookie),
		oauth::form(&fields).into_bytes(),
	)?;
	let said = accepted(&answer)?;
	if number(&said["status"]) == Some(1.0) {
		Ok(())
	} else {
		Err(refused(&said["status_verbose"]))
	}
}

fn accepted(answer: &Answer) -> Result<Value, Problem> {
	if answer.status != 200 {
		return Err(Failure::Status(answer.status).into());
	}
	answer.json().ok_or_else(|| refused(&Value::Null))
}

/// A refusal, with the reason the server gives if it is short and plain.
fn refused(reason: &Value) -> Problem {
	let reason = reason
		.as_str()
		.map(str::trim)
		.filter(|reason| !reason.is_empty() && reason.len() <= 200 && !reason.contains('<'));
	Problem::Other(match reason {
		Some(reason) => format!("{NAME} did not take it: {reason}"),
		None => format!("{NAME} did not take it. Try again later."),
	})
}

/// The fields of a product that `food` can fill in, out of those that `known`,
/// its record, leaves open.
fn gaps(known: Option<&Value>, food: &Food, language: &str) -> Vec<(String, String)> {
	let is_open = |field: &str| {
		known.is_none_or(|known| match &known[field] {
			Value::Null => true,
			Value::String(text) => text.trim().is_empty(),
			Value::Array(parts) => parts.is_empty(),
			_ => false,
		})
	};
	let mut fields = Vec::new();
	let mut fill = |name: &str, value: &str| {
		if !value.trim().is_empty() {
			fields.push((name.to_owned(), value.trim().to_owned()));
		}
	};
	if known.is_none() {
		fill("lang", language);
	}
	let name = format!("product_name_{language}");
	if is_open("product_name") && is_open(&name) {
		fill(&name, &food.name);
	}
	if is_open("brands") {
		fill("brands", &food.brand);
	}
	if is_open("serving_size")
		&& let Some(serving) = food.serving
	{
		fill(
			"serving_size",
			&format!("{} {}", trimmed(serving, 2), food.base_unit()),
		);
	}

	// All values of a product are for the same amount, so these can only join
	// others that are for 100 g too.
	let is_known = |names: &[&str]| {
		known.is_some_and(|known| {
			names.iter().any(|name| {
				["", "_100g", "_serving", "_value"]
					.iter()
					.any(|end| !known["nutriments"][format!("{name}{end}")].is_null())
			})
		})
	};
	let names = |nutrient: Nutrient| match nutrient {
		Nutrient::Energy => vec!["energy", "energy-kcal", "energy-kj"],
		Nutrient::Sodium => vec!["sodium", "salt"],
		nutrient => vec![nutrient.open_food_facts().0],
	};
	let has_any = Nutrient::ALL.iter().any(|one| is_known(&names(*one)));
	let is_per_100 = known.is_none_or(|known| known["nutrition_data_per"].as_str() == Some("100g"));
	if has_any && !is_per_100 {
		return fields;
	}
	let mut values = Vec::new();
	for nutrient in Nutrient::ALL {
		let Some(value) = food
			.per_100
			.get(*nutrient)
			.filter(|_| !is_known(&names(*nutrient)))
		else {
			continue;
		};
		let (name, scale) = nutrient.open_food_facts();
		// In grams, after rounding what a serving was worked out from.
		let value = (value * 100.0).round() / 100.0 / scale;
		let unit = if *nutrient == Nutrient::Energy {
			"kcal"
		} else {
			"g"
		};
		values.push((format!("nutriment_{name}"), trimmed(value, 9)));
		values.push((format!("nutriment_{name}_unit"), unit.to_owned()));
	}
	if !values.is_empty() {
		// Also what it calls 100 ml.
		fields.push(("nutrition_data_per".into(), "100g".into()));
		fields.extend(values);
	}
	fields
}

#[cfg(test)]
mod tests {
	use super::super::http::{serve, serve_with};
	use super::super::nutrients::Nutrients;
	use super::super::open_food_facts::TURN;
	use super::*;
	use serde_json::json;

	const CODE: &str = "7394376616228";
	const COOKIE: &str = "Set-Cookie: session=user_id&ada&user_session&s1; path=/; HttpOnly";

	fn servers(url: &str) -> Servers {
		Servers {
			search: String::new(),
			products: url.into(),
		}
	}

	fn account() -> (tempfile::TempDir, Account) {
		let directory = tempfile::tempdir().unwrap();
		let account = Account::at(directory.path().join("secrets.json"));
		(directory, account)
	}

	fn sign_in(account: &Account) {
		let session = Session {
			user: "ada".into(),
			cookie: "session=s1".into(),
		};
		secrets::write(&account.path().unwrap(), OPEN_FOOD_FACTS_SESSION, &session).unwrap();
	}

	fn biscuits() -> Food {
		Food {
			code: CODE.into(),
			name: "Oat & honey biscuits".into(),
			brand: "Acme".into(),
			serving: Some(12.5),
			per_100: Nutrients {
				kcal: Some(480.0),
				carbs: Some(60.0),
				fat: Some(100.0 / 6.0),
				protein: Some(7.0),
				sodium: Some(120.0),
				vitamin_d: Some(5.0),
				..Nutrients::default()
			},
			..Food::default()
		}
	}

	fn contribution(values: Option<Food>) -> Contribution {
		Contribution {
			code: CODE.into(),
			language: "de",
			picture: b"JPEG".to_vec(),
			values,
		}
	}

	fn field<'a>(fields: &'a [(String, String)], name: &str) -> Option<&'a str> {
		fields
			.iter()
			.find(|(field, _)| field == name)
			.map(|(_, value)| value.as_str())
	}

	#[test]
	fn signing_in_keeps_the_session_and_not_the_password() {
		let (directory, account) = account();
		let (url, server) = serve_with(vec![
			(403, "", json!({"status": 0})),
			(200, COOKIE, json!({"status": 1, "user_id": "ada"})),
			(200, "", json!({})),
		]);
		let servers = servers(&url);
		assert!(account.sign_in(&servers, "ada", "").is_err());
		let wrong = account.sign_in(&servers, "ada", "wrong").unwrap_err();
		assert!(wrong.contains("did not accept"), "{wrong}");
		assert_eq!(account.user(), Ok(None));

		// With the address, the server says what the name is.
		let user = account.sign_in(&servers, " ada@example.org ", "p&ss word");
		assert_eq!(user.as_deref(), Ok("ada"));
		assert_eq!(account.user(), Ok(Some("ada".into())));
		let kept = std::fs::read_to_string(directory.path().join("secrets.json")).unwrap();
		assert!(kept.contains("user_session&s1") && !kept.contains("ss word"));
		assert!(!format!("{:?}", account.session()).contains("s1"));

		account.sign_out(&servers).unwrap();
		assert_eq!(account.user(), Ok(None));
		let requests = server.join().unwrap();
		assert!(
			requests[1].starts_with("POST /cgi/auth.pl "),
			"not in the address"
		);
		assert!(requests[1].contains("user_id=ada%40example.org&password=p%26ss"));
		assert!(requests[2].starts_with("POST /cgi/session.pl "));
		assert!(requests[2].contains("user_session&s1") && requests[2].ends_with("length=logout"));
	}

	#[test]
	fn signing_out_works_without_a_connection() {
		let (_directory, account) = account();
		sign_in(&account);
		account.sign_out(&servers("http://127.0.0.1:1")).unwrap();
		assert_eq!(account.user(), Ok(None));
	}

	#[test]
	fn a_new_product_gets_the_picture_and_the_values() {
		let _turn = TURN.lock().unwrap_or_else(|error| error.into_inner());
		let (_directory, account) = account();
		sign_in(&account);
		let (url, server) = serve(vec![
			(200, json!({"status": 1})),
			(404, json!({"status": 0})),
			(200, json!({"status": "status ok", "imgid": 3})),
			(200, json!({"status": 1, "status_verbose": "fields saved"})),
		]);
		send(&servers(&url), &account, &contribution(Some(biscuits()))).unwrap();
		let requests = server.join().unwrap();
		let picture = &requests[2];
		assert!(picture.starts_with("POST /cgi/product_image_upload.pl "));
		for part in [
			"name=\"imagefield\"\r\n\r\nnutrition_de\r\n",
			"name=\"imgupload_nutrition_de\"; filename=",
			"\r\n\r\nJPEG\r\n",
			"name=\"app_name\"\r\n\r\nZenosyne",
			"session=s1",
		] {
			assert!(picture.contains(part), "{part}: {picture}");
		}
		let values = &requests[3];
		for part in [
			"product_name_de=Oat%20%26%20honey%20biscuits",
			"nutriment_energy-kcal=480&",
			"nutrition_data_per=100g",
		] {
			assert!(values.contains(part), "{part}: {values}");
		}
		assert!(requests.iter().all(|request| !request.contains("password")));
	}

	#[test]
	fn nothing_is_sent_once_the_session_has_ended() {
		let (_directory, account) = account();
		let what = contribution(None);
		let nowhere = servers("http://127.0.0.1:1");
		assert_eq!(send(&nowhere, &account, &what), Err(Problem::SignedOut));
		sign_in(&account);
		let offline = send(&nowhere, &account, &what);
		assert!(matches!(offline, Err(Problem::Other(_))));
		assert!(account.user().unwrap().is_some(), "it may still be good");
		let (url, server) = serve(vec![(403, json!({"status": 0}))]);
		assert_eq!(
			send(&servers(&url), &account, &what),
			Err(Problem::SignedOut)
		);
		assert_eq!(account.user(), Ok(None));
		assert_eq!(server.join().unwrap().len(), 1);
	}

	#[test]
	fn a_refused_picture_says_why_and_one_that_is_there_is_fine() {
		let (_directory, account) = account();
		sign_in(&account);
		let answers = |said: Value| serve(vec![(200, json!({"status": 1})), (200, said)]).0;
		let send = |said| send(&servers(&answers(said)), &account, &contribution(None));
		let there = json!({"status": "status not ok", "imgid": 7, "error": "already"});
		assert_eq!(send(there), Ok(()));
		let small = json!({"status": "status not ok", "imgid": -4, "error": "Too small"});
		assert_eq!(
			send(small),
			Err(Problem::Other(
				"Open Food Facts did not take it: Too small".into()
			))
		);
	}

	#[test]
	fn values_are_given_in_grams() {
		let fields = gaps(None, &biscuits(), "de");
		for (name, value) in [
			("lang", "de"),
			("brands", "Acme"),
			("serving_size", "12.5 g"),
			("nutriment_fat", "16.67"),
			("nutriment_sodium", "0.12"),
			("nutriment_sodium_unit", "g"),
			("nutriment_vitamin-d", "0.000005"),
			("nutriment_energy-kcal_unit", "kcal"),
		] {
			assert_eq!(field(&fields, name), Some(value), "{name}");
		}
		assert_eq!(field(&fields, "nutriment_fiber"), None, "it is not known");
	}

	#[test]
	fn what_others_entered_stays() {
		let known = json!({
			"product_name": "Haferkekse", "brands": "", "nutrition_data_per": "100g",
			"nutriments": {"energy-kj_100g": 2000, "salt_100g": 0.3, "nova-group": 4},
		});
		let fields = gaps(Some(&known), &biscuits(), "de");
		for name in [
			"lang",
			"product_name_de",
			"nutriment_energy-kcal",
			"nutriment_sodium",
		] {
			assert_eq!(field(&fields, name), None, "{name}");
		}
		assert_eq!(field(&fields, "brands"), Some("Acme"));
		assert_eq!(field(&fields, "nutriment_proteins"), Some("7"));

		// Values for 100 g would turn those for a serving into nonsense.
		let mut known = known;
		known["nutrition_data_per"] = json!("serving");
		let fields = gaps(Some(&known), &biscuits(), "de");
		assert!(!fields.iter().any(|(name, _)| name.starts_with("nutri")));
		known["nutriments"] = json!({"nova-group": 4});
		let fields = gaps(Some(&known), &biscuits(), "de");
		assert_eq!(field(&fields, "nutrition_data_per"), Some("100g"));
	}

	#[test]
	fn values_nobody_can_check_are_kept_back() {
		assert!(has_values(&biscuits()));
		let mut slice = biscuits();
		slice.unweighed = true;
		assert!(!has_values(&slice));
		let mut impossible = biscuits();
		impossible.per_100.fat = Some(90.0);
		assert!(!has_values(&impossible));
		assert!(!has_values(&Food::default()));
	}

	#[test]
	fn a_picture_loses_what_the_camera_wrote_into_it() {
		let jpeg = |width, height| {
			let mut file = Vec::new();
			JpegEncoder::new(&mut file)
				.encode_image(&image::RgbImage::new(width, height))
				.unwrap();
			file
		};
		// An Exif block that turns the picture on its side, with a secret after it.
		let mut exif =
			b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0".to_vec();
		exif.extend_from_slice(b"HOME ADDRESS");
		let mut file = jpeg(800, 400);
		let length = u16::try_from(exif.len() + 2).unwrap().to_be_bytes();
		let block = [&[0xFF, 0xE1], &length[..], &exif].concat();
		file.splice(2..2, block);

		let sent = prepared(&file).unwrap();
		let has = |file: &[u8], text: &[u8]| file.windows(text.len()).any(|part| part == text);
		assert!(has(&file, b"HOME ADDRESS"));
		assert!(!has(&sent, b"HOME ADDRESS") && !has(&sent, b"Exif"));
		let picture = image::load_from_memory(&sent).unwrap();
		assert_eq!((picture.width(), picture.height()), (400, 800), "upright");

		let large = image::load_from_memory(&prepared(&jpeg(4000, 1000)).unwrap()).unwrap();
		assert_eq!((large.width(), large.height()), (3000, 750));
		assert!(prepared(&jpeg(300, 100)).unwrap_err().contains("too small"));
	}

	#[test]
	fn a_language_is_found_by_its_tag() {
		assert_eq!(language("de-AT"), "de");
		assert_eq!(language("pt_BR"), "pt");
		assert_eq!(language("no"), "nb");
		assert_eq!(language("ja"), "en");
		assert_eq!(language(""), "en");
	}
}
