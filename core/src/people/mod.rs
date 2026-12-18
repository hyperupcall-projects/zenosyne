//! People: the contacts of every signed-in Google account, and the Workspace
//! directories those accounts belong to. The renderer-agnostic half, shared by
//! the iced People screen and the Dioxus People sheet.
//!
//! Each account is its own [`Book`], so a person saved in two accounts stays two
//! contacts and it is always clear which account a change goes to. Contacts are
//! read in full and searched here. A directory can run to thousands of people,
//! so it is only ever asked about what was typed.
//!
//! A contact keeps the JSON Google sent. An [`Edit`] changes the fields it
//! touched within that JSON and sends only those, so whatever the screen has no
//! control for (a phonetic name, a structured address) comes through unharmed.
//!
//! Everything Google sends goes into [`cache`]. That includes its answer to an
//! edit, which is the contact as Google now holds it: the list, the editor and
//! the cache all take that rather than what was typed.
//!
//! As in Google Contacts, a favorite is a contact in the system group
//! [`STARRED`], and a label is one of the account's own contact groups. The
//! list can be narrowed to either with a [`Filter`], or by typing `is:starred`
//! or `label:Name` in the search ([`Query`]).

pub mod api;
pub mod cache;
pub mod photo;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub use api::{Directory, Group, Problem};

/// How many of a section's rows are drawn at first: laying out thousands of
/// them would be felt on every redraw, and search is the way through that many.
pub const PAGE: usize = 200;
/// Waits for a pause in typing before asking Google.
pub const SEARCH_DELAY: std::time::Duration = std::time::Duration::from_millis(350);
/// A single letter would match a good part of any directory.
pub const MIN_SEARCH: usize = 2;

const EMAIL_KINDS: &[&str] = &["home", "work", "other"];
const PHONE_KINDS: &[&str] = &["mobile", "work", "home", "other"];
const ADDRESS_KINDS: &[&str] = &["home", "work", "other"];
const URL_KINDS: &[&str] = &["homePage", "work", "blog", "profile", "other"];

/// The parts of a stored address that say the same thing as its one-line form.
/// Editing that line has to drop them or Google would keep the old address.
const ADDRESS_PARTS: &[&str] = &[
	"poBox",
	"streetAddress",
	"extendedAddress",
	"city",
	"region",
	"postalCode",
	"country",
	"countryCode",
];

/// The system group Google Contacts calls Favorites: a starred contact is a
/// member of it.
pub const STARRED: &str = "contactGroups/starred";

/// How many background colors an avatar without a photo can have. Each app
/// picks the colors; [`Contact::tint`] picks which of them a contact gets.
pub const TINTS: usize = 8;

/// What the account is called when the calendar's own sign-in is used and its
/// address could not be looked up.
pub const PRIMARY_LABEL: &str = "Google Calendar account";

/// A signed-in Google account. Holds no credentials, only which account to find
/// them for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Login {
	/// What to call it in a message: an address, or the calendar account.
	pub label: String,
	which: Which,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
enum Which {
	/// The account the calendar is signed in with.
	Primary,
	/// An account connected in the desktop's Settings, by address.
	Extra(String),
}

impl Login {
	/// The calendar's sign-in, called `label`.
	pub fn primary(label: &str) -> Self {
		Self {
			label: label.to_owned(),
			which: Which::Primary,
		}
	}

	/// The calendar's sign-in, before its address is known.
	pub fn unidentified() -> Self {
		Self::primary(PRIMARY_LABEL)
	}

	/// An account connected besides the calendar's.
	pub fn extra(email: &str) -> Self {
		Self {
			label: email.to_owned(),
			which: Which::Extra(email.to_owned()),
		}
	}

	/// Whether this is the calendar's sign-in, which is renewed from a
	/// different place than a connected account.
	pub fn is_primary(&self) -> bool {
		self.which == Which::Primary
	}

	/// The calendar's sign-in, when its address could not be looked up.
	pub fn is_unidentified(&self) -> bool {
		self.is_primary() && self.label == PRIMARY_LABEL
	}

	/// The address of a connected account; `None` for the calendar's.
	pub fn extra_email(&self) -> Option<&str> {
		match &self.which {
			Which::Primary => None,
			Which::Extra(email) => Some(email),
		}
	}
}

/// A multi-valued field of a contact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum List {
	Emails,
	Phones,
	Addresses,
	Urls,
}

impl List {
	pub const ALL: [List; 4] = [List::Emails, List::Phones, List::Addresses, List::Urls];

	/// The field's name in the People API.
	pub fn field(self) -> &'static str {
		match self {
			List::Emails => "emailAddresses",
			List::Phones => "phoneNumbers",
			List::Addresses => "addresses",
			List::Urls => "urls",
		}
	}

	/// Which key of an entry holds the text that is edited.
	fn value_key(self) -> &'static str {
		match self {
			List::Addresses => "formattedValue",
			_ => "value",
		}
	}

	pub fn kinds(self) -> &'static [&'static str] {
		match self {
			List::Emails => EMAIL_KINDS,
			List::Phones => PHONE_KINDS,
			List::Addresses => ADDRESS_KINDS,
			List::Urls => URL_KINDS,
		}
	}

	/// The kinds to offer for `current`: the usual ones, and whatever Google
	/// already had if it is none of them.
	pub fn kinds_with(self, current: &str) -> Vec<String> {
		let mut kinds: Vec<String> = self.kinds().iter().map(|kind| (*kind).to_owned()).collect();
		if !current.is_empty() && !kinds.iter().any(|kind| kind == current) {
			kinds.push(current.to_owned());
		}
		kinds
	}
}

/// A contact, or a person in a directory.
#[derive(Debug, Clone, PartialEq)]
pub struct Contact {
	pub resource: String,
	/// As Google sent it.
	person: Value,
	pub name: String,
	pub emails: Vec<String>,
	pub phones: Vec<String>,
	pub company: String,
	pub title: String,
	pub notes: String,
	pub labels: Vec<String>,
	/// A favorite, in Google Contacts' words: a member of [`STARRED`].
	pub starred: bool,
	/// Where to fetch the contact's picture, if it has one of its own rather
	/// than the letter Google draws for everyone else.
	pub photo: Option<String>,
	/// Everything searchable, in lower case.
	search: String,
}

impl Contact {
	pub fn parse(person: Value, groups: &[Group]) -> Option<Self> {
		let resource = person["resourceName"].as_str()?.to_owned();
		let emails = values(&person, List::Emails);
		let phones = values(&person, List::Phones);
		let company = text_at(&person["organizations"][0]["name"]);
		let title = text_at(&person["organizations"][0]["title"]);
		let notes = text_at(&person["biographies"][0]["value"]);
		let labels: Vec<String> = member_groups(&person)
			.iter()
			.filter_map(|resource| groups.iter().find(|group| group.resource == *resource))
			.map(|group| group.name.clone())
			.collect();
		let starred = member_groups(&person).iter().any(|group| group == STARRED);
		let photo = photo_of(&person);
		let name = [
			text_at(&person["names"][0]["displayName"]),
			emails.first().cloned().unwrap_or_default(),
			phones.first().cloned().unwrap_or_default(),
			company.clone(),
		]
		.into_iter()
		.find(|name| !name.is_empty())
		.unwrap_or_else(|| "Unnamed contact".to_owned());
		let search = [
			name.as_str(),
			&emails.join(" "),
			&phones.join(" "),
			&company,
			&title,
			&notes,
			&labels.join(" "),
		]
		.join("\n")
		.to_lowercase();
		Some(Self {
			resource,
			person,
			name,
			emails,
			phones,
			company,
			title,
			notes,
			labels,
			starred,
			photo,
			search,
		})
	}

	/// The JSON Google sent.
	pub fn person(&self) -> &Value {
		&self.person
	}

	/// Whether the contact is everything `query` asks for: every word appears
	/// somewhere in it, and it has the favorite and labels the query names.
	pub fn matches(&self, query: &str) -> bool {
		self.fits(&Query::parse(query))
	}

	/// [`Contact::matches`], for a query already read.
	pub fn fits(&self, query: &Query) -> bool {
		(!query.favorites || self.starred)
			&& query.labels.iter().all(|label| self.has_label(label))
			&& query.words.iter().all(|word| self.search.contains(word))
	}

	/// Whether the contact has the label called `name`, in any case.
	pub fn has_label(&self, name: &str) -> bool {
		self.labels.iter().any(|label| same_name(label, name))
	}

	/// The line of the notes that explains why the contact matched, since the
	/// notes are not otherwise on show in the list.
	pub fn note_hint(&self, query: &str) -> Option<&str> {
		let words = Query::parse(query).words;
		let name = self.name.to_lowercase();
		if words.is_empty() || words.iter().all(|word| name.contains(word.as_str())) {
			return None;
		}
		self.notes.lines().find(|line| {
			let line = line.to_lowercase();
			words.iter().any(|word| line.contains(word.as_str()))
		})
	}

	/// What stands in for a missing photo: the first letter or digit of the
	/// name, as Google Contacts shows.
	pub fn initial(&self) -> String {
		self.name
			.chars()
			.find(|c| c.is_alphanumeric())
			.map(|c| c.to_uppercase().collect())
			.unwrap_or_else(|| "?".to_owned())
	}

	/// Which of the [`TINTS`] avatar colors is this contact's. Follows the
	/// resource, so a contact keeps its color when renamed.
	pub fn tint(&self) -> usize {
		// FNV-1a: stable from run to run, unlike the standard hasher.
		let hash = self
			.resource
			.bytes()
			.fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
				(hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
			});
		(hash % TINTS as u64) as usize
	}

	/// The update that adds the contact to Favorites or takes it out: its
	/// memberships, and nothing else, as Google Contacts' star does.
	pub fn star_patch(&self, starred: bool) -> (Vec<&'static str>, Value) {
		let mut edit = Edit::new(self, false);
		edit.labels.retain(|group| group != STARRED);
		if starred {
			edit.labels.push(STARRED.to_owned());
		}
		edit.patch()
	}

	/// The one line under the name: how to reach them, and where they work.
	pub fn summary(&self) -> String {
		let reach = self.emails.first().or(self.phones.first());
		[reach.map(String::as_str), Some(self.company.as_str())]
			.into_iter()
			.flatten()
			.filter(|part| !part.is_empty() && *part != self.name)
			.collect::<Vec<_>>()
			.join(" · ")
	}

	pub fn sort_key(&self) -> String {
		self.name.to_lowercase()
	}
}

fn text_at(value: &Value) -> String {
	value.as_str().unwrap_or_default().to_owned()
}

/// Whether two label names are the same in any case, Unicode included,
/// without making lower-case copies: the list asks this of every contact on
/// every redraw.
fn same_name(a: &str, b: &str) -> bool {
	let (a, b) = (a.trim(), b.trim());
	a.chars()
		.flat_map(char::to_lowercase)
		.eq(b.chars().flat_map(char::to_lowercase))
}

fn source_type(entry: &Value) -> &str {
	entry["metadata"]["source"]["type"]
		.as_str()
		.unwrap_or_default()
}

/// The picture to show: the contact's own, else the one on their Google or
/// Workspace profile. Google's generated letters are left to the app, which
/// draws its own.
fn photo_of(person: &Value) -> Option<String> {
	person["photos"]
		.as_array()?
		.iter()
		.filter(|photo| !photo["default"].as_bool().unwrap_or(false))
		.filter(|photo| photo["url"].as_str().is_some_and(|url| !url.is_empty()))
		.min_by_key(|photo| match source_type(photo) {
			"CONTACT" => 0,
			"PROFILE" => 1,
			_ => 2,
		})
		.and_then(|photo| photo["url"].as_str())
		.map(str::to_owned)
}

/// Puts the photos of a read that included profiles (see [`api::photos`])
/// into the contacts as read from the contact source alone. The rest of each
/// contact stays as that source has it, so an edit sends nothing of a profile.
pub fn merge_photos(people: &mut [Value], photos: Vec<Value>) {
	let mut by_resource: std::collections::HashMap<String, Value> = photos
		.into_iter()
		.filter_map(|mut person| {
			let resource = person["resourceName"].as_str()?.to_owned();
			Some((resource, person["photos"].take()))
		})
		.filter(|(_, photos)| photos.as_array().is_some_and(|all| !all.is_empty()))
		.collect();
	for person in people {
		let found = person["resourceName"]
			.as_str()
			.and_then(|resource| by_resource.remove(resource));
		if let (Some(photos), Some(fields)) = (found, person.as_object_mut()) {
			fields.insert("photos".to_owned(), photos);
		}
	}
}

/// Google answers an edit from the contact source alone, without the profile
/// photo the list had. That photo is kept, since the edit did not touch it.
fn keep_profile_photos(old: &Value, new: &mut Value) {
	let kept: Vec<Value> = old["photos"]
		.as_array()
		.into_iter()
		.flatten()
		.filter(|photo| source_type(photo) != "CONTACT")
		.cloned()
		.collect();
	if kept.is_empty() || !new.is_object() {
		return;
	}
	let mut photos: Vec<Value> = new["photos"]
		.as_array()
		.into_iter()
		.flatten()
		.filter(|photo| source_type(photo) == "CONTACT")
		.cloned()
		.collect();
	photos.extend(kept);
	new["photos"] = Value::Array(photos);
}

fn values(person: &Value, list: List) -> Vec<String> {
	person[list.field()]
		.as_array()
		.into_iter()
		.flatten()
		.map(|entry| text_at(&entry[list.value_key()]))
		.filter(|value| !value.is_empty())
		.collect()
}

fn member_groups(person: &Value) -> Vec<String> {
	person["memberships"]
		.as_array()
		.into_iter()
		.flatten()
		.filter_map(|member| member["contactGroupMembership"]["contactGroupResourceName"].as_str())
		.map(str::to_owned)
		.collect()
}

pub fn parse_all(people: Vec<Value>, groups: &[Group]) -> Vec<Contact> {
	people
		.into_iter()
		.filter_map(|person| Contact::parse(person, groups))
		.collect()
}

/// Whether `query` is long enough to ask a directory about. A search for
/// favorites or a label is about the account's own contacts: a directory has
/// neither.
pub fn searches_directory(query: &str) -> bool {
	let query = Query::parse(query);
	!query.own_only() && query.text().chars().count() >= MIN_SEARCH
}

/// What was typed in the search box, read: the words to find, and the
/// filters Google Contacts' sidebar offers, typed as `is:starred` (or
/// `is:favorite`) and `label:Family` (or `label:"Book club"`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
	/// In lower case.
	pub words: Vec<String>,
	/// Only favorites.
	pub favorites: bool,
	/// Only contacts with every one of these labels, by name in lower case.
	pub labels: Vec<String>,
}

const FAVORITE_WORDS: &[&str] = &[
	"starred",
	"star",
	"favorite",
	"favorites",
	"favourite",
	"favourites",
];

impl Query {
	pub fn parse(text: &str) -> Self {
		let mut query = Self::default();
		for token in tokens(text) {
			let lower = token.to_lowercase();
			if let Some(what) = lower.strip_prefix("is:")
				&& FAVORITE_WORDS.contains(&what)
			{
				query.favorites = true;
			} else if let Some(label) = lower.strip_prefix("label:")
				&& !label.trim().is_empty()
			{
				query.labels.push(label.trim().to_owned());
			} else {
				query.words.push(lower);
			}
		}
		query
	}

	/// The words, as the text a directory is asked about.
	pub fn text(&self) -> String {
		self.words.join(" ")
	}

	/// Narrowed to what only the account's own contacts have.
	pub fn own_only(&self) -> bool {
		self.favorites || !self.labels.is_empty()
	}
}

/// Splits on spaces, except within double quotes, which are dropped. Each
/// token keeps the quoted text whole, so `label:"Book club"` is one token.
fn tokens(text: &str) -> Vec<String> {
	let mut tokens = Vec::new();
	let mut current = String::new();
	let mut quoted = false;
	for c in text.chars() {
		match c {
			'"' => quoted = !quoted,
			c if c.is_whitespace() && !quoted => {
				if !current.is_empty() {
					tokens.push(std::mem::take(&mut current));
				}
			}
			c => current.push(c),
		}
	}
	if !current.is_empty() {
		tokens.push(current);
	}
	tokens
}

/// Which contacts the list shows, as chosen beside the search: Google
/// Contacts' sidebar.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Filter {
	#[default]
	All,
	Favorites,
	/// A label, by name. Two accounts' labels of the same name are one here.
	Label(String),
}

impl Filter {
	pub fn admits(&self, contact: &Contact) -> bool {
		match self {
			Filter::All => true,
			Filter::Favorites => contact.starred,
			Filter::Label(name) => contact.has_label(name),
		}
	}

	/// The label chosen, if one is.
	pub fn label(&self) -> Option<&str> {
		match self {
			Filter::Label(name) => Some(name),
			_ => None,
		}
	}
}

/// A label as the filter offers it: the name, and how many of the shown
/// accounts' contacts have it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelCount {
	pub name: String,
	pub count: usize,
}

/// The labels of `books`, once per name in any case, sorted, with how many
/// contacts have each. A label nobody has yet is still offered, as Google
/// Contacts lists empty labels.
pub fn label_counts<'a>(books: impl IntoIterator<Item = &'a Book>) -> Vec<LabelCount> {
	let mut labels: Vec<LabelCount> = Vec::new();
	for book in books {
		for group in &book.groups {
			// A contact's labels are its account's group names exactly.
			let count = book
				.contacts
				.iter()
				.filter(|contact| contact.labels.contains(&group.name))
				.count();
			match labels
				.iter_mut()
				.find(|label| same_name(&label.name, &group.name))
			{
				Some(label) => label.count += count,
				None => labels.push(LabelCount {
					name: group.name.clone(),
					count,
				}),
			}
		}
	}
	labels.sort_by_key(|label| label.name.to_lowercase());
	labels
}

/// Favorites first, as Google Contacts lists them above everyone else, each
/// part in the order given.
pub fn favorites_first<'a>(contacts: Vec<&'a Contact>) -> (Vec<&'a Contact>, Vec<&'a Contact>) {
	contacts.into_iter().partition(|contact| contact.starred)
}

/// One signed-in account and what it holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Book {
	pub login: Login,
	pub contacts: Vec<Contact>,
	pub groups: Vec<Group>,
	pub loading: bool,
	pub problem: Option<Problem>,
	/// What the directory section shows, in Google's order once it has answered.
	pub directory: Vec<Contact>,
	/// Everyone a directory search has ever returned. A new search looks here
	/// first, so results appear at once and without a connection.
	pub directory_seen: Vec<Contact>,
	pub searching: bool,
	pub directory_problem: Option<Problem>,
	/// Google said this account is not part of a Workspace domain.
	pub no_directory: bool,
}

impl Book {
	/// An account whose contacts are on their way.
	pub fn new(login: Login) -> Self {
		Self {
			login,
			contacts: Vec::new(),
			groups: Vec::new(),
			loading: true,
			problem: None,
			directory: Vec::new(),
			directory_seen: Vec::new(),
			searching: false,
			directory_problem: None,
			no_directory: false,
		}
	}

	/// An account with nothing on its way.
	pub fn idle(login: Login) -> Self {
		Self {
			loading: false,
			..Self::new(login)
		}
	}

	pub fn account(&self) -> &str {
		&self.login.label
	}

	/// The Workspace domain to search, as far as can be told without asking.
	pub fn directory_domain(&self) -> Option<&str> {
		if !self.may_search() {
			return None;
		}
		self.account().rsplit_once('@').map(|(_, domain)| domain)
	}

	/// The directory section's heading.
	pub fn directory_title(&self) -> String {
		match self.directory_domain() {
			Some(domain) => format!("{domain} directory"),
			None => format!("{} directory", self.account()),
		}
	}

	pub fn may_search(&self) -> bool {
		!self.no_directory && api::may_have_directory(self.account())
	}

	/// `contacts` that match `query`.
	pub fn matching(&self, query: &str) -> Vec<&Contact> {
		self.shown(query, &Filter::All)
	}

	/// `contacts` that `filter` admits and that match `query`.
	pub fn shown(&self, query: &str, filter: &Filter) -> Vec<&Contact> {
		let query = Query::parse(query);
		self.contacts
			.iter()
			.filter(|contact| filter.admits(contact) && contact.fits(&query))
			.collect()
	}

	/// How many contacts are favorites.
	pub fn favorites(&self) -> usize {
		self.contacts
			.iter()
			.filter(|contact| contact.starred)
			.count()
	}

	/// The contact saved as `resource`.
	pub fn contact(&self, resource: &str) -> Option<&Contact> {
		self.contacts
			.iter()
			.find(|contact| contact.resource == resource)
	}

	/// Shows what is already known of `query`, until Google answers.
	pub fn show_seen(&mut self, query: &str) {
		self.directory = self
			.directory_seen
			.iter()
			.filter(|person| person.matches(query))
			.cloned()
			.collect();
	}

	/// Google's answer replaces what is shown, and adds to what is known.
	pub fn show_found(&mut self, found: Vec<Contact>) {
		self.remember(&found);
		self.directory = found;
	}

	pub fn remember(&mut self, found: &[Contact]) {
		for person in found {
			match self
				.directory_seen
				.iter_mut()
				.find(|seen| seen.resource == person.resource)
			{
				Some(seen) => *seen = person.clone(),
				None => self.directory_seen.push(person.clone()),
			}
		}
	}

	/// Google said there is no directory to search.
	pub fn has_no_directory(&mut self) {
		self.no_directory = true;
		self.directory.clear();
		self.directory_seen.clear();
	}

	/// Takes in a fresh read of the account.
	pub fn loaded(&mut self, people: Vec<Value>, groups: Vec<Group>) {
		self.contacts = parse_all(people, &groups);
		self.contacts.sort_by_key(Contact::sort_key);
		self.groups = groups;
		self.problem = None;
	}

	/// Puts `person`, as Google returned it, in place of the contact it was,
	/// or adds it. `None` if Google's answer could not be read.
	pub fn store(&mut self, mut person: Value) -> Option<Contact> {
		if let Some(old) = person["resourceName"]
			.as_str()
			.and_then(|resource| self.contact(resource))
		{
			keep_profile_photos(&old.person, &mut person);
		}
		let contact = Contact::parse(person, &self.groups)?;
		match self
			.contacts
			.iter_mut()
			.find(|c| c.resource == contact.resource)
		{
			Some(slot) => *slot = contact.clone(),
			None => self.contacts.push(contact.clone()),
		}
		self.contacts.sort_by_key(Contact::sort_key);
		Some(contact)
	}

	/// Takes in a label just created.
	pub fn add_group(&mut self, group: Group) {
		self.groups.push(group);
		self.groups.sort_by_key(|group| group.name.to_lowercase());
	}

	/// Takes in a label's new name, and shows it on every contact that has it.
	pub fn rename_group(&mut self, resource: &str, name: &str) {
		if let Some(group) = self.groups.iter_mut().find(|g| g.resource == resource) {
			group.name = name.to_owned();
		}
		self.groups.sort_by_key(|group| group.name.to_lowercase());
		self.relabel();
	}

	/// Takes a deleted label off the list and off every contact. Their
	/// memberships change in Google too, so the account wants reloading before
	/// its contacts are edited again.
	pub fn remove_group(&mut self, resource: &str) {
		self.groups.retain(|group| group.resource != resource);
		self.relabel();
	}

	/// Reads every contact's labels again, after the labels changed.
	fn relabel(&mut self) {
		let people = self.contacts.drain(..).map(|c| c.person).collect();
		self.contacts = parse_all(people, &self.groups);
		self.contacts.sort_by_key(Contact::sort_key);
	}

	/// The label called `name`, in any case.
	pub fn group_named(&self, name: &str) -> Option<&Group> {
		self.groups
			.iter()
			.find(|group| group.name.eq_ignore_ascii_case(name.trim()))
	}

	/// The contact already saved under one of `emails`, so a directory entry
	/// leads to it instead of to a duplicate.
	pub fn saved_with_email(&self, emails: &[String]) -> Option<&Contact> {
		self.contacts.iter().find(|contact| {
			contact
				.emails
				.iter()
				.any(|mine| emails.iter().any(|email| email.eq_ignore_ascii_case(mine)))
		})
	}
}

/// Someone who can be invited to an event or made its organizer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invitee {
	pub name: String,
	pub email: String,
}

/// Everyone matching `query` across all connected accounts' contacts and
/// directories, plus `extras` (such as people seen on calendar events), once
/// per address and leaving out `taken`. Contacts come first.
pub fn search_invitees<'a>(
	books: &[Book],
	extras: impl IntoIterator<Item = (&'a str, &'a str)>,
	query: &str,
	taken: &[String],
) -> Vec<Invitee> {
	let trimmed = query.trim();
	let words: Vec<String> = trimmed
		.to_lowercase()
		.split_whitespace()
		.map(str::to_owned)
		.collect();
	let saved = books.iter().flat_map(|book| &book.contacts);
	let directory = books
		.iter()
		.flat_map(|book| book.directory.iter().chain(&book.directory_seen));
	let mut found: Vec<Invitee> = Vec::new();
	let mut push = |name: &str, email: &str| {
		let email = email.trim();
		if email.is_empty() {
			return;
		}
		let known = |other: &str| other.eq_ignore_ascii_case(email);
		if !taken.iter().any(|t| known(t)) && !found.iter().any(|f| known(&f.email)) {
			found.push(Invitee {
				name: name.to_owned(),
				email: email.to_owned(),
			});
		}
	};
	for contact in saved
		.chain(directory)
		.filter(|c| words.is_empty() || c.matches(trimmed))
	{
		for email in &contact.emails {
			push(&contact.name, email);
		}
	}
	for (name, email) in extras {
		let email_trimmed = email.trim();
		if email_trimmed.is_empty() {
			continue;
		}
		if !words.is_empty() {
			let haystack = format!("{} {}", name.to_lowercase(), email_trimmed.to_lowercase());
			if !words.iter().all(|word| haystack.contains(word.as_str())) {
				continue;
			}
		}
		push(name, email_trimmed);
	}
	found
}

/// One line of a multi-valued field in the editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
	pub value: String,
	pub kind: String,
	/// Its position in the JSON Google sent. `None` for a new line.
	source: Option<usize>,
}

impl Entry {
	/// A line that is not yet in Google.
	pub fn new(value: impl Into<String>, kind: impl Into<String>) -> Self {
		Self {
			value: value.into(),
			kind: kind.into(),
			source: None,
		}
	}
}

fn entries_of(person: &Value, list: List) -> Vec<Entry> {
	person[list.field()]
		.as_array()
		.into_iter()
		.flatten()
		.enumerate()
		.map(|(index, entry)| Entry {
			value: text_at(&entry[list.value_key()]),
			kind: text_at(&entry["type"]),
			source: Some(index),
		})
		.collect()
}

/// Lines worth keeping, tidied, so a blank line or stray space is not a change.
fn normalized(entries: &[Entry]) -> Vec<Entry> {
	entries
		.iter()
		.map(|entry| Entry {
			value: entry.value.trim().to_owned(),
			kind: entry.kind.clone(),
			source: entry.source,
		})
		.filter(|entry| !entry.value.is_empty())
		.collect()
}

/// A copy of an entry with what only Google may write taken out.
fn clean(entry: &Value) -> Value {
	let mut entry = entry.clone();
	if let Some(fields) = entry.as_object_mut() {
		for key in ["metadata", "formattedType", "canonicalForm"] {
			fields.remove(key);
		}
	}
	entry
}

/// What a single-line text box of the editor edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
	GivenName,
	FamilyName,
	Company,
	Title,
	NewLabel,
}

/// A contact being edited, or a directory entry being read.
#[derive(Debug, Clone, PartialEq)]
pub struct Edit {
	pub contact: Contact,
	/// A directory entry: its domain owns it, so it cannot be changed from here.
	pub read_only: bool,
	pub given: String,
	pub family: String,
	pub company: String,
	pub title: String,
	pub emails: Vec<Entry>,
	pub phones: Vec<Entry>,
	pub addresses: Vec<Entry>,
	pub urls: Vec<Entry>,
	/// The resource names of the account's labels this contact has.
	pub labels: Vec<String>,
	pub new_label: String,
	pub notes: String,
}

impl Edit {
	pub fn new(contact: &Contact, read_only: bool) -> Self {
		let person = &contact.person;
		Self {
			contact: contact.clone(),
			read_only,
			given: text_at(&person["names"][0]["givenName"]),
			family: text_at(&person["names"][0]["familyName"]),
			company: contact.company.clone(),
			title: contact.title.clone(),
			emails: entries_of(person, List::Emails),
			phones: entries_of(person, List::Phones),
			addresses: entries_of(person, List::Addresses),
			urls: entries_of(person, List::Urls),
			labels: member_groups(person),
			new_label: String::new(),
			notes: contact.notes.clone(),
		}
	}

	pub fn entries(&self, list: List) -> &[Entry] {
		match list {
			List::Emails => &self.emails,
			List::Phones => &self.phones,
			List::Addresses => &self.addresses,
			List::Urls => &self.urls,
		}
	}

	pub fn entries_mut(&mut self, list: List) -> &mut Vec<Entry> {
		match list {
			List::Emails => &mut self.emails,
			List::Phones => &mut self.phones,
			List::Addresses => &mut self.addresses,
			List::Urls => &mut self.urls,
		}
	}

	pub fn field(&self, field: Field) -> &str {
		match field {
			Field::GivenName => &self.given,
			Field::FamilyName => &self.family,
			Field::Company => &self.company,
			Field::Title => &self.title,
			Field::NewLabel => &self.new_label,
		}
	}

	pub fn set_field(&mut self, field: Field, value: String) {
		match field {
			Field::GivenName => self.given = value,
			Field::FamilyName => self.family = value,
			Field::Company => self.company = value,
			Field::Title => self.title = value,
			Field::NewLabel => self.new_label = value,
		}
	}

	pub fn set_entry(&mut self, list: List, index: usize, value: String) {
		if let Some(entry) = self.entries_mut(list).get_mut(index) {
			entry.value = value;
		}
	}

	pub fn set_kind(&mut self, list: List, index: usize, kind: String) {
		if let Some(entry) = self.entries_mut(list).get_mut(index) {
			entry.kind = kind;
		}
	}

	pub fn add_entry(&mut self, list: List) {
		self.entries_mut(list).push(Entry::new("", ""));
	}

	pub fn remove_entry(&mut self, list: List, index: usize) {
		if index < self.entries(list).len() {
			self.entries_mut(list).remove(index);
		}
	}

	pub fn toggle_label(&mut self, resource: String) {
		match self.labels.iter().position(|label| *label == resource) {
			Some(at) => {
				self.labels.remove(at);
			}
			None => self.labels.push(resource),
		}
	}

	/// Selects an existing label and empties the box it was typed in.
	pub fn choose_label(&mut self, resource: String) {
		if !self.labels.contains(&resource) {
			self.labels.push(resource);
		}
		self.new_label.clear();
	}

	pub fn dirty(&self) -> bool {
		!self.read_only && !self.changed_fields().is_empty()
	}

	/// The People API fields that differ from what Google sent.
	pub fn changed_fields(&self) -> Vec<&'static str> {
		let person = &self.contact.person;
		let mut fields = Vec::new();
		if self.given.trim() != text_at(&person["names"][0]["givenName"]).trim()
			|| self.family.trim() != text_at(&person["names"][0]["familyName"]).trim()
		{
			fields.push("names");
		}
		if self.company.trim() != self.contact.company.trim()
			|| self.title.trim() != self.contact.title.trim()
		{
			fields.push("organizations");
		}
		for list in List::ALL {
			if normalized(self.entries(list)) != normalized(&entries_of(person, list)) {
				fields.push(list.field());
			}
		}
		if self.notes.trim_end() != self.contact.notes.trim_end() {
			fields.push("biographies");
		}
		let (mut mine, mut theirs) = (self.labels.clone(), member_groups(person));
		mine.sort();
		theirs.sort();
		if mine != theirs {
			fields.push("memberships");
		}
		fields
	}

	/// The update to send: the changed fields, and the sources Google checks to
	/// be sure nobody else has changed the contact since it was read.
	pub fn patch(&self) -> (Vec<&'static str>, Value) {
		let person = &self.contact.person;
		let fields = self.changed_fields();
		let sources: Vec<Value> = person["metadata"]["sources"]
			.as_array()
			.into_iter()
			.flatten()
			.filter(|source| source["type"].as_str() == Some("CONTACT"))
			.cloned()
			.collect();
		let mut body = json!({
			"resourceName": self.contact.resource,
			"etag": person["etag"],
			"metadata": { "sources": sources },
		});
		for field in &fields {
			body[*field] = match *field {
				"names" => self.names_value(),
				"organizations" => self.organizations_value(),
				"biographies" => self.notes_value(),
				"memberships" => self.memberships_value(),
				_ => {
					let list = List::ALL
						.into_iter()
						.find(|list| list.field() == *field)
						.expect("every other field is a list");
					self.list_value(list)
				}
			};
		}
		(fields, body)
	}

	fn names_value(&self) -> Value {
		let mut name = clean(&self.contact.person["names"][0]);
		if !name.is_object() {
			name = json!({});
		}
		// Google composes these from the parts, and would rather believe them.
		for key in ["displayName", "displayNameLastFirst", "unstructuredName"] {
			name.as_object_mut().map(|name| name.remove(key));
		}
		name["givenName"] = json!(self.given.trim());
		name["familyName"] = json!(self.family.trim());
		if self.given.trim().is_empty() && self.family.trim().is_empty() {
			return json!([]);
		}
		json!([name])
	}

	/// The editor edits the first organization; any others are passed along.
	fn organizations_value(&self) -> Value {
		let all = self.contact.person["organizations"].as_array();
		let mut first = all
			.and_then(|all| all.first())
			.map(clean)
			.unwrap_or_else(|| json!({}));
		first["name"] = json!(self.company.trim());
		first["title"] = json!(self.title.trim());
		let keep_first = !self.company.trim().is_empty() || !self.title.trim().is_empty();
		let rest = all.into_iter().flatten().skip(1).map(clean);
		Value::Array(
			keep_first
				.then_some(first)
				.into_iter()
				.chain(rest)
				.collect(),
		)
	}

	fn list_value(&self, list: List) -> Value {
		let originals = self.contact.person[list.field()].as_array();
		let entries = normalized(self.entries(list))
			.into_iter()
			.map(|entry| {
				let original = entry
					.source
					.and_then(|index| originals.and_then(|all| all.get(index)));
				let mut value = original.map(clean).unwrap_or_else(|| json!({}));
				let same_text =
					original.is_some_and(|o| text_at(&o[list.value_key()]).trim() == entry.value);
				if list == List::Addresses && !same_text {
					for part in ADDRESS_PARTS {
						value.as_object_mut().map(|value| value.remove(*part));
					}
				}
				value[list.value_key()] = json!(entry.value);
				match (entry.kind.is_empty(), value.as_object_mut()) {
					(false, Some(fields)) => {
						fields.insert("type".to_owned(), json!(entry.kind));
					}
					(true, Some(fields)) => {
						fields.remove("type");
					}
					_ => {}
				}
				value
			})
			.collect();
		Value::Array(entries)
	}

	fn notes_value(&self) -> Value {
		let text = self.notes.trim_end();
		if text.is_empty() {
			return json!([]);
		}
		let mut notes = clean(&self.contact.person["biographies"][0]);
		if !notes.is_object() {
			notes = json!({ "contentType": "TEXT_PLAIN" });
		}
		notes["value"] = json!(text);
		json!([notes])
	}

	/// Memberships the editor does not show, such as "My Contacts", stay. Google
	/// refuses an update that would leave a contact in no group at all.
	fn memberships_value(&self) -> Value {
		let memberships = self.contact.person["memberships"].as_array();
		let mine = member_groups(&self.contact.person);
		let keep = memberships.into_iter().flatten().filter(|member| {
			member["contactGroupMembership"]["contactGroupResourceName"]
				.as_str()
				.is_none_or(|resource| self.labels.iter().any(|label| label == resource))
		});
		let added = self
			.labels
			.iter()
			.filter(|label| !mine.contains(label))
			.map(|label| membership(label));
		let mut all: Vec<Value> = keep.map(clean).chain(added).collect();
		if all.is_empty() {
			all.push(membership("contactGroups/myContacts"));
		}
		Value::Array(all)
	}

	/// The same changes, made to `contact` as Google now has it after a change
	/// of its memberships alone, such as a star. The labels added or removed
	/// here stay added or removed.
	pub fn rebase(&self, contact: &Contact) -> Edit {
		let before = member_groups(&self.contact.person);
		let after = member_groups(&contact.person);
		let added = self.labels.iter().filter(|label| !before.contains(label));
		let removed: Vec<&String> = before
			.iter()
			.filter(|label| !self.labels.contains(label))
			.collect();
		let mut labels: Vec<String> = after
			.iter()
			.filter(|label| !removed.contains(label))
			.cloned()
			.collect();
		for label in added {
			if !labels.contains(label) {
				labels.push(label.clone());
			}
		}
		Edit {
			contact: contact.clone(),
			labels,
			..self.clone()
		}
	}

	/// A new contact holding this directory entry's details.
	pub fn as_new_contact(&self) -> Value {
		let person = &self.contact.person;
		let mut body = json!({});
		if let Some(name) = person["names"].as_array().and_then(|names| names.first()) {
			let mut name = clean(name);
			for key in ["displayName", "displayNameLastFirst", "unstructuredName"] {
				name.as_object_mut().map(|name| name.remove(key));
			}
			body["names"] = json!([name]);
		}
		for field in [
			"emailAddresses",
			"phoneNumbers",
			"organizations",
			"addresses",
			"urls",
		] {
			if let Some(entries) = person[field].as_array() {
				body[field] = Value::Array(entries.iter().map(clean).collect());
			}
		}
		body
	}
}

fn membership(group: &str) -> Value {
	json!({ "contactGroupMembership": { "contactGroupResourceName": group } })
}

#[cfg(test)]
mod search_tests {
	use super::*;

	#[test]
	fn search_invitees_searches_books_and_extras_from_one_character() {
		let mut book = Book::idle(Login::primary("me@example.com"));
		book.contacts.push(
			Contact::parse(
				json!({
					"resourceName": "people/1",
					"names": [{"displayName": "Ada Lovelace"}],
					"emailAddresses": [{"value": "ada@example.com"}],
				}),
				&[],
			)
			.unwrap(),
		);
		let extras = vec![("Grace Hopper", "grace@navy.mil")];
		let found = search_invitees(&[book.clone()], extras.iter().copied(), "a", &[]);
		assert_eq!(found.len(), 2);
		assert_eq!(found[0].email, "ada@example.com");
		assert_eq!(found[1].email, "grace@navy.mil");
		let filtered = search_invitees(&[book], extras, "grace", &["ada@example.com".to_owned()]);
		assert_eq!(filtered.len(), 1);
		assert_eq!(filtered[0].email, "grace@navy.mil");
	}
}

#[cfg(test)]
mod favorites_tests {
	use super::*;

	fn group(id: &str, name: &str) -> Group {
		Group {
			resource: format!("contactGroups/{id}"),
			name: name.to_owned(),
		}
	}

	fn membership_of(group: &str) -> Value {
		json!({ "contactGroupMembership": { "contactGroupResourceName": group } })
	}

	fn person(resource: &str, name: &str, groups: &[&str]) -> Value {
		json!({
			"resourceName": resource,
			"etag": "e1",
			"metadata": { "sources": [{ "type": "CONTACT", "id": "1", "etag": "s1" }] },
			"names": [{ "displayName": name, "givenName": name }],
			"emailAddresses": [{ "value": format!("{}@example.org", name.to_lowercase()) }],
			"memberships": groups.iter().map(|g| membership_of(g)).collect::<Vec<_>>(),
		})
	}

	fn photo(url: &str, source: &str, default: bool) -> Value {
		json!({ "url": url, "default": default, "metadata": { "source": { "type": source } } })
	}

	#[test]
	fn a_starred_contact_is_a_favorite_and_shows_its_own_picture_first() {
		let mut ada = person("people/1", "Ada", &[STARRED, "contactGroups/myContacts"]);
		ada["photos"] = json!([
			photo("https://g/letter", "PROFILE", true),
			photo("https://g/profile", "PROFILE", false),
			photo("https://g/mine", "CONTACT", false),
		]);
		let ada = Contact::parse(ada, &[]).unwrap();
		assert!(ada.starred);
		assert!(ada.labels.is_empty(), "favorites is not one of the labels");
		assert_eq!(ada.photo.as_deref(), Some("https://g/mine"));

		let mut grace = person("people/2", "grace", &[]);
		grace["photos"] = json!([photo("https://g/letter", "CONTACT", true)]);
		let grace = Contact::parse(grace, &[]).unwrap();
		assert!(!grace.starred);
		assert_eq!(grace.photo, None, "Google's letters are drawn by the app");
		assert_eq!(grace.initial(), "G");
		assert!(grace.tint() < TINTS);
		assert_eq!(grace.tint(), grace.tint());
	}

	#[test]
	fn the_search_reads_favorites_and_labels_quoted_or_not() {
		let query = Query::parse(r#"Ada is:Starred label:"Book Club" label:work"#);
		assert_eq!(query.words, ["ada"]);
		assert!(query.favorites);
		assert_eq!(query.labels, ["book club", "work"]);
		assert!(query.own_only());
		assert!(Query::parse("is:favorite").favorites);
		assert!(!Query::parse("is:busy").favorites);

		let groups = [group("1", "Book club")];
		let starred = Contact::parse(
			person("people/1", "Ada", &[STARRED, "contactGroups/1"]),
			&groups,
		)
		.unwrap();
		let plain = Contact::parse(person("people/2", "Ada", &[]), &groups).unwrap();
		for query in [
			"is:starred",
			"ada is:favorite",
			r#"label:"book club""#,
			"label:BOOK",
		] {
			let wanted = query != "label:BOOK";
			assert_eq!(starred.matches(query), wanted, "{query}");
		}
		let summer = Contact::parse(
			person("people/3", "Eve", &["contactGroups/2"]),
			&[group("2", "Été")],
		)
		.unwrap();
		assert!(summer.matches("label:été") && Filter::Label("ÉTÉ".to_owned()).admits(&summer));
		assert!(!plain.matches("is:starred"));
		assert!(!plain.matches(r#"label:"Book club""#));
		assert!(plain.matches("ada"));
		// Directories have no favorites or labels, and aren't asked.
		assert!(!searches_directory("is:starred ada"));
		assert!(!searches_directory("label:work ada"));
		assert!(searches_directory("ada"));
	}

	#[test]
	fn a_filter_admits_favorites_or_a_label_in_any_case() {
		let groups = [group("1", "Family")];
		let ada = Contact::parse(person("people/1", "Ada", &[STARRED]), &groups).unwrap();
		let grace =
			Contact::parse(person("people/2", "Grace", &["contactGroups/1"]), &groups).unwrap();
		assert!(Filter::All.admits(&ada) && Filter::All.admits(&grace));
		assert!(Filter::Favorites.admits(&ada) && !Filter::Favorites.admits(&grace));
		let family = Filter::Label("FAMILY".to_owned());
		assert!(!family.admits(&ada) && family.admits(&grace));
		let (favorites, others) = favorites_first(vec![&grace, &ada]);
		assert_eq!(favorites[0].name, "Ada");
		assert_eq!(others[0].name, "Grace");
	}

	#[test]
	fn a_star_sends_only_the_memberships_and_keeps_the_rest() {
		let contact = Contact::parse(
			person(
				"people/1",
				"Ada",
				&["contactGroups/myContacts", "contactGroups/1"],
			),
			&[],
		)
		.unwrap();
		let (fields, body) = contact.star_patch(true);
		assert_eq!(fields, ["memberships"]);
		assert_eq!(body["etag"], "e1");
		assert_eq!(body["metadata"]["sources"][0]["etag"], "s1");
		assert_eq!(
			body["memberships"],
			json!([
				membership_of("contactGroups/myContacts"),
				membership_of("contactGroups/1"),
				membership_of(STARRED),
			])
		);
		assert!(body.get("names").is_none());

		let mut starred = contact.person().clone();
		starred["memberships"] = body["memberships"].clone();
		let starred = Contact::parse(starred, &[]).unwrap();
		let (fields, body) = starred.star_patch(false);
		assert_eq!(fields, ["memberships"]);
		assert_eq!(
			body["memberships"],
			json!([
				membership_of("contactGroups/myContacts"),
				membership_of("contactGroups/1"),
			])
		);
	}

	#[test]
	fn profile_pictures_join_the_contacts_and_survive_an_edit() {
		let mut people = vec![
			person("people/1", "Ada", &[]),
			person("people/2", "Grace", &[]),
		];
		merge_photos(
			&mut people,
			vec![
				json!({ "resourceName": "people/1", "photos": [photo("https://g/ada", "PROFILE", false)] }),
				json!({ "resourceName": "people/9", "photos": [photo("https://g/x", "PROFILE", false)] }),
			],
		);
		assert_eq!(people[0]["photos"][0]["url"], "https://g/ada");
		assert!(people[1].get("photos").is_none());

		let mut book = Book::idle(Login::primary("me@example.org"));
		book.loaded(people, Vec::new());
		assert_eq!(book.contacts[0].photo.as_deref(), Some("https://g/ada"));
		// Google answers an edit from the contact source alone.
		let mut answer = person("people/1", "Augusta", &[]);
		answer["etag"] = json!("e2");
		let stored = book.store(answer).unwrap();
		assert_eq!(stored.name, "Augusta");
		assert_eq!(stored.photo.as_deref(), Some("https://g/ada"));
		// A photo of the contact's own, newly set, still comes first.
		let mut answer = person("people/1", "Augusta", &[]);
		answer["photos"] = json!([photo("https://g/new", "CONTACT", false)]);
		assert_eq!(
			book.store(answer).unwrap().photo.as_deref(),
			Some("https://g/new")
		);
	}

	#[test]
	fn an_open_edit_keeps_its_changes_on_top_of_a_star() {
		let groups = [group("1", "Family"), group("2", "Work")];
		let before =
			Contact::parse(person("people/1", "Ada", &["contactGroups/1"]), &groups).unwrap();
		let mut edit = Edit::new(&before, false);
		edit.given = "Augusta".to_owned();
		edit.toggle_label("contactGroups/2".to_owned());
		edit.toggle_label("contactGroups/1".to_owned());

		let mut after = person("people/1", "Ada", &["contactGroups/1", STARRED]);
		after["etag"] = json!("e2");
		let after = Contact::parse(after, &groups).unwrap();
		let rebased = edit.rebase(&after);
		assert_eq!(rebased.given, "Augusta");
		assert_eq!(rebased.labels, [STARRED, "contactGroups/2"]);
		let (fields, body) = rebased.patch();
		assert_eq!(fields, ["names", "memberships"]);
		assert_eq!(body["etag"], "e2");
		assert!(
			body["memberships"]
				.as_array()
				.unwrap()
				.contains(&membership_of(STARRED)),
			"the star stays"
		);
	}

	#[test]
	fn labels_are_counted_once_per_name_and_follow_a_rename_or_delete() {
		let mut mine = Book::idle(Login::extra("me@example.org"));
		mine.loaded(
			vec![
				person("people/1", "Ada", &["contactGroups/1"]),
				person("people/2", "Grace", &["contactGroups/1", "contactGroups/2"]),
			],
			vec![group("1", "Family"), group("2", "Work")],
		);
		let mut work = Book::idle(Login::extra("me@work.example"));
		work.loaded(
			vec![person("people/3", "Hedy", &["contactGroups/7"])],
			vec![group("7", "family"), group("8", "Empty")],
		);
		let counts = label_counts([&mine, &work]);
		let counted: Vec<(&str, usize)> =
			counts.iter().map(|l| (l.name.as_str(), l.count)).collect();
		assert_eq!(counted, [("Empty", 0), ("Family", 3), ("Work", 1)]);

		mine.rename_group("contactGroups/1", "Relatives");
		assert_eq!(mine.contacts[0].labels, ["Relatives"]);
		assert!(mine.contacts[0].matches("relatives"));
		mine.remove_group("contactGroups/2");
		assert_eq!(mine.contacts[1].labels, ["Relatives"]);
		assert_eq!(mine.groups.len(), 1);
		assert_eq!(
			mine.shown("", &Filter::Label("relatives".to_owned())).len(),
			2
		);
	}
}
