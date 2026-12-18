//! The People screen: the contacts of every signed-in Google account, and the
//! Workspace directories those accounts belong to.
//!
//! What a contact is, how it is searched and how an edit becomes an update is
//! shared with the Dioxus app in [`zenosyne_core::people`]. This is the iced
//! screen's state: which accounts are loaded, what is being searched, which
//! favorites or label the list is narrowed to, the pictures fetched so far,
//! and the contact open in the side panel.

use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::path::PathBuf;

use iced::Task;
use iced::widget::text_editor;
use serde_json::Value;

use crate::app::{Message, State};
use crate::blocking::{self, WorkerFailed};
use crate::config::CalendarSettings;
use crate::integrations::accounts::{self, Login};

pub use zenosyne_core::people::{
	Book, Contact, Edit, Entry, Field, Filter, Group, Invitee, LabelCount, List, MIN_SEARCH, PAGE,
	Problem, Query, SEARCH_DELAY, STARRED, TINTS, api, cache, favorites_first, label_counts,
	parse_all, photo, search_invitees,
};

impl From<WorkerFailed> for Problem {
	fn from(failed: WorkerFailed) -> Self {
		Problem::other(failed.to_string())
	}
}

/// Where to go once unsaved changes have been dealt with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
	Open(Target),
	Close,
}

/// A row of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
	pub account: String,
	pub resource: String,
	pub directory: bool,
}

/// What the side panel is showing: a contact being edited, or a directory entry
/// being read. The fields being edited are its [`Edit`].
pub struct Draft {
	pub account: String,
	login: Login,
	edit: Edit,
	/// The editor for [`Edit::notes`], which it keeps up to date.
	pub notes: text_editor::Content,
	pub saving: bool,
	pub saved: bool,
	pub creating_label: bool,
	pub problem: Option<Problem>,
	/// Asked to go elsewhere with unsaved changes: the panel asks first.
	pub pending: Option<Next>,
}

impl Deref for Draft {
	type Target = Edit;

	fn deref(&self) -> &Edit {
		&self.edit
	}
}

impl DerefMut for Draft {
	fn deref_mut(&mut self) -> &mut Edit {
		&mut self.edit
	}
}

impl Draft {
	fn new(login: &Login, contact: &Contact, read_only: bool) -> Self {
		Self {
			account: login.label.clone(),
			login: login.clone(),
			edit: Edit::new(contact, read_only),
			notes: text_editor::Content::with_text(&contact.notes),
			saving: false,
			saved: false,
			creating_label: false,
			problem: None,
			pending: None,
		}
	}

	/// Replaces the notes, in the editor and in what will be saved.
	#[cfg(test)]
	fn set_notes(&mut self, text: &str) {
		self.notes = text_editor::Content::with_text(text);
		self.edit.notes = self.notes.text();
	}
}

/// A contact's picture, once asked for.
#[derive(Debug, Clone)]
pub enum Photo {
	Loading,
	/// Decoded already, so drawing it costs nothing more.
	Ready(iced::widget::image::Handle),
	/// It could not be fetched or read. The initial stands in for it.
	Missing,
}

/// A star on its way to Google.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Starring {
	account: String,
	resource: String,
	starred: bool,
}

/// What is being done to the label the list is narrowed to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LabelTool {
	/// Its new name, as typed so far.
	Renaming(String),
	/// Asking before it is deleted.
	Deleting,
	/// Google has been asked, by this many accounts still to answer.
	Working(usize),
}

/// Everything the People screen holds.
#[derive(Default)]
pub struct Store {
	/// Only real app startup reaches Google or the disk; test stores stay isolated.
	live: bool,
	cache_path: Option<PathBuf>,
	/// Where pictures are kept between runs.
	photo_dir: Option<PathBuf>,
	pub books: Vec<Book>,
	/// Finding out which accounts are signed in.
	pub listing: bool,
	pub query: String,
	/// Show only this account.
	pub account: Option<String>,
	/// Show only favorites, or one label: Google Contacts' sidebar.
	pub filter: Filter,
	/// Further pages shown of every section.
	pub more: usize,
	pub draft: Option<Draft>,
	/// Pictures by address.
	pub photos: HashMap<String, Photo>,
	starring: Vec<Starring>,
	pub label_tool: Option<LabelTool>,
	/// What went wrong with something done from the list, such as a star.
	pub notice: Option<Problem>,
	generation: u64,
	search_generation: u64,
	guest_generation: u64,
	/// The guest picker has asked for up-to-date contacts this session.
	guests_refreshed: bool,
}

impl Store {
	/// Starts talking to Google, and picks up the contacts from the last run.
	pub fn go_live(&mut self, cache_path: Option<PathBuf>) {
		self.live = true;
		if let Some(path) = &cache_path {
			self.books = cache::load(path);
		}
		self.cache_path = cache_path;
	}

	/// Keeps fetched pictures in `dir`, and looks there before asking Google.
	pub fn keep_photos_in(&mut self, dir: Option<PathBuf>) {
		self.photo_dir = dir;
	}

	pub fn shown_books(&self) -> impl Iterator<Item = &Book> {
		self.books.iter().filter(|book| {
			self.account
				.as_deref()
				.is_none_or(|account| account == book.account())
		})
	}

	/// `book`'s contacts that the filter admits and that match the search.
	pub fn visible<'a>(&self, book: &'a Book) -> Vec<&'a Contact> {
		book.shown(&self.query, &self.filter)
	}

	/// How many rows each section draws.
	pub fn limit(&self) -> usize {
		PAGE * (self.more + 1)
	}

	/// Whether the directories are searched too. Favorites and labels are the
	/// account's own: a directory has neither.
	pub fn searches_directory(&self) -> bool {
		self.filter == Filter::All && zenosyne_core::people::searches_directory(&self.query)
	}

	/// The words a directory is asked about, without `is:` and `label:`.
	fn directory_query(&self) -> String {
		Query::parse(&self.query).text()
	}

	/// The labels of the shown accounts, with how many contacts have each.
	pub fn labels(&self) -> Vec<LabelCount> {
		label_counts(self.shown_books())
	}

	/// How many of the shown accounts' contacts are favorites.
	pub fn favorites(&self) -> usize {
		self.shown_books().map(Book::favorites).sum()
	}

	/// How many contacts the shown accounts have.
	pub fn contact_count(&self) -> usize {
		self.shown_books().map(|book| book.contacts.len()).sum()
	}

	/// Whether the star shows as on: what was asked for, while Google has yet
	/// to answer.
	pub fn is_starred(&self, account: &str, contact: &Contact) -> bool {
		self.starring
			.iter()
			.find(|s| s.account == account && s.resource == contact.resource)
			.map_or(contact.starred, |s| s.starred)
	}

	/// Whether this contact's star is on its way to Google.
	pub fn is_starring(&self, account: &str, resource: &str) -> bool {
		self.starring
			.iter()
			.any(|s| s.account == account && s.resource == resource)
	}

	pub fn photo(&self, contact: &Contact) -> Option<&iced::widget::image::Handle> {
		match self.photos.get(contact.photo.as_deref()?)? {
			Photo::Ready(handle) => Some(handle),
			_ => None,
		}
	}

	pub fn is_open(&self, account: &str, resource: &str) -> bool {
		self.draft
			.as_ref()
			.is_some_and(|d| d.account == account && d.contact.resource == resource)
	}

	/// Whether this contact's change is still on its way to Google.
	pub fn is_saving(&self, account: &str, resource: &str) -> bool {
		self.is_open(account, resource) && self.draft.as_ref().is_some_and(|d| d.saving)
	}

	/// The open contact, as the account now has it.
	pub fn open_contact(&self) -> Option<&Contact> {
		let draft = self.draft.as_ref()?;
		let book = self.books.iter().find(|b| b.account() == draft.account)?;
		if draft.read_only {
			return book
				.directory
				.iter()
				.chain(&book.directory_seen)
				.find(|c| c.resource == draft.contact.resource);
		}
		book.contact(&draft.contact.resource)
	}

	fn book_mut(&mut self, account: &str) -> Option<&mut Book> {
		self.books.iter_mut().find(|book| book.account() == account)
	}

	fn open(&mut self, target: &Target) {
		let Some(book) = self.books.iter().find(|b| b.account() == target.account) else {
			return;
		};
		let source = if target.directory {
			&book.directory
		} else {
			&book.contacts
		};
		if let Some(contact) = source.iter().find(|c| c.resource == target.resource) {
			self.draft = Some(Draft::new(&book.login, contact, target.directory));
		}
	}
}

/// How many people the guest picker suggests at a time.
const GUEST_SUGGESTIONS: usize = 8;

impl Store {
	/// Everyone matching `query` from every account's contacts and directory,
	/// once per address, leaving out `taken`. Contacts come first.
	pub fn invitees(&self, query: &str, taken: &[String]) -> Vec<Invitee> {
		if query.trim().chars().count() < MIN_SEARCH {
			return Vec::new();
		}
		let mut found = search_invitees(&self.books, std::iter::empty(), query, taken);
		found.truncate(GUEST_SUGGESTIONS);
		found
	}

	/// Everyone matching `query` across all connected accounts' contacts,
	/// Workspace directories, and people seen on loaded calendar events,
	/// once per address and leaving out `taken`.
	pub fn search_people(
		&self,
		events: &[crate::calendar::Event],
		query: &str,
		taken: &[String],
	) -> Vec<Invitee> {
		search_invitees(
			&self.books,
			crate::calendar::event_people(events),
			query,
			taken,
		)
	}
}

/// Ensures contacts from all connected accounts have been refreshed at least
/// once this session (e.g. when opening the organizer picker).
pub fn ensure_contacts_loaded(state: &mut State) -> Task<Message> {
	let people = &mut state.people;
	if !people.live || people.guests_refreshed || people.listing {
		return Task::none();
	}
	people.guests_refreshed = true;
	refresh(state)
}

/// What the guest/organizer picker's search needs from Google: contacts that
/// may never have been loaded, as the People screen is what normally asks for
/// them, and the directory, which is only ever searched.
pub fn search_guests(state: &mut State, query: &str) -> Task<Message> {
	let people = &mut state.people;
	people.guest_generation += 1;
	if !people.live {
		return Task::none();
	}
	let refresh_task = if people.guests_refreshed || people.listing {
		Task::none()
	} else {
		people.guests_refreshed = true;
		refresh(state)
	};
	if query.trim().chars().count() < MIN_SEARCH {
		return refresh_task;
	}
	let generation = state.people.guest_generation;
	let query = query.trim().to_owned();
	Task::batch([
		refresh_task,
		blocking::run(move || std::thread::sleep(SEARCH_DELAY))
			.map(move |()| Message::People(Action::GuestSearchDue(generation, query.clone()))),
	])
}

#[derive(Debug, Clone)]
pub enum Action {
	/// Pictures fetched, by address. `None` for one that could not be had.
	PhotosFetched(Vec<(String, Option<iced::widget::image::Handle>)>),
	FilterChosen(Filter),
	/// Star or unstar a saved contact: account, resource.
	StarToggled(String, String),
	Starred(String, String, Result<Value, Problem>),
	NoticeDismissed,
	/// Start renaming the label the list is narrowed to.
	RenameLabel,
	LabelNameEdited(String),
	RenameLabelSubmitted,
	/// Account, label resource, and Google's answer.
	LabelRenamed(String, String, Result<Group, Problem>),
	/// Ask before deleting the label the list is narrowed to.
	DeleteLabel,
	DeleteLabelConfirmed,
	LabelDeleted(String, String, Result<(), Problem>),
	LabelToolClosed,
	GuestSearchDue(u64, String),
	GuestsFound(u64, String, Result<api::Directory, Problem>),
	Refresh,
	Listed(u64, Result<Vec<Login>, String>),
	Loaded(u64, String, Result<(Vec<Value>, Vec<Group>), Problem>),
	QueryChanged(String),
	SearchDue(u64),
	DirectoryFound(u64, String, Result<api::Directory, Problem>),
	AccountChosen(Option<String>),
	ShowMore,
	Open(Target),
	Close,
	/// Throw away the unsaved changes and carry on to wherever was asked for.
	Discard,
	KeepEditing,
	Revert,
	FieldEdited(Field, String),
	EntryEdited(List, usize, String),
	EntryKindChosen(List, usize, String),
	EntryAdded(List),
	EntryRemoved(List, usize),
	LabelToggled(String),
	NewLabelSubmitted,
	LabelCreated(String, Result<Group, Problem>),
	NotesEdited(text_editor::Action),
	Save,
	Saved(String, Result<Value, Problem>),
	/// Save a directory entry to the account's own contacts.
	AddToContacts,
	Added(String, Result<Value, Problem>),
}

/// Writes the books to the cache on a scratch thread.
fn persist(state: &State) -> Task<Message> {
	let Some(path) = state.people.cache_path.clone() else {
		return Task::none();
	};
	let snapshot = match cache::snapshot(&state.people.books) {
		Ok(snapshot) => snapshot,
		Err(error) => {
			log::warn!("could not prepare the contacts cache: {error}");
			return Task::none();
		}
	};
	blocking::run(move || {
		if let Err(error) = snapshot.write(&path) {
			log::warn!("could not save the contacts cache: {error}");
		}
	})
	.map(|()| Message::Ignored)
}

/// Removes the accounts `signed_out` picks, from the screen and from the disk.
fn forget(state: &mut State, signed_out: impl Fn(&Login) -> bool) -> Task<Message> {
	let people = &mut state.people;
	let before = people.books.len();
	people.books.retain(|book| !signed_out(&book.login));
	if people.draft.as_ref().is_some_and(|d| signed_out(&d.login)) {
		people.draft = None;
	}
	if people.books.len() == before {
		return Task::none();
	}
	persist(state)
}

/// The calendar's sign-in has ended.
pub fn forget_primary(state: &mut State) -> Task<Message> {
	forget(state, Login::is_primary)
}

/// A connected account was removed.
pub fn forget_account(state: &mut State, email: &str) -> Task<Message> {
	forget(state, |login| {
		!login.is_primary() && login.label.eq_ignore_ascii_case(email)
	})
}

/// Reloads everything. Results of an earlier refresh still on their way are
/// ignored when they arrive.
pub fn refresh(state: &mut State) -> Task<Message> {
	let people = &mut state.people;
	if !people.live {
		return Task::none();
	}
	people.generation += 1;
	people.listing = true;
	let generation = people.generation;
	let settings = state.config.calendar.clone();
	let listed = blocking::run(move || Ok(accounts::identified(&settings)))
		.map(move |logins| Message::People(Action::Listed(generation, logins)));
	// The cached contacts are on show meanwhile, so their pictures can come.
	Task::batch([listed, fetch_photos(state)])
}

fn load(settings: CalendarSettings, login: &Login) -> Result<(Vec<Value>, Vec<Group>), Problem> {
	let token = accounts::token(&settings, login).map_err(Problem::sign_in)?;
	let groups = api::groups(&token)?;
	Ok((api::contacts_with_photos(&token)?, groups))
}

/// How many pictures one worker fetches, one after another. Enough workers
/// to fill a page of rows quickly without a thread per picture.
const PHOTOS_PER_WORKER: usize = 8;

/// Fetches the pictures of the rows on show that have not been asked for.
/// Contacts loaded for the guest picker have no rows on show.
fn fetch_photos(state: &mut State) -> Task<Message> {
	if state.screen != crate::app::Screen::People {
		return Task::none();
	}
	let people = &mut state.people;
	if !people.live {
		return Task::none();
	}
	let limit = people.limit();
	let directory = people.searches_directory();
	let mut wanted: Vec<String> = Vec::new();
	for book in people.shown_books() {
		let contacts = people.visible(book);
		// Favorites are listed above the page of everyone else.
		let rows = contacts.len().min(limit + book.favorites());
		let found = directory.then_some(&book.directory).into_iter().flatten();
		for contact in contacts.into_iter().take(rows).chain(found.take(limit)) {
			if let Some(url) = &contact.photo
				&& !people.photos.contains_key(url)
				&& !wanted.contains(url)
			{
				wanted.push(url.clone());
			}
		}
	}
	if let Some(url) = people.draft.as_ref().and_then(|d| d.contact.photo.as_ref())
		&& !people.photos.contains_key(url)
		&& !wanted.contains(url)
	{
		wanted.push(url.clone());
	}
	for url in &wanted {
		people.photos.insert(url.clone(), Photo::Loading);
	}
	let dir = people.photo_dir.clone();
	Task::batch(wanted.chunks(PHOTOS_PER_WORKER).map(|urls| {
		let (urls, dir) = (urls.to_vec(), dir.clone());
		let asked = urls.clone();
		blocking::run(move || {
			Some(
				urls.into_iter()
					.map(|url| {
						let picture = photo::fetch(dir.as_deref(), &url).and_then(decode);
						(url, picture)
					})
					.collect::<Vec<_>>(),
			)
		})
		// A worker that died leaves its pictures missing rather than loading.
		.map(move |found| {
			let found =
				found.unwrap_or_else(|| asked.iter().map(|url| (url.clone(), None)).collect());
			Message::People(Action::PhotosFetched(found))
		})
	}))
}

/// The picture, decoded off the interface thread. `None` if it is no picture.
fn decode(bytes: Vec<u8>) -> Option<iced::widget::image::Handle> {
	let encoded = iced::widget::image::Handle::from_bytes(bytes);
	let decoded = iced::advanced::graphics::image::load(&encoded).ok()?;
	let (width, height) = decoded.dimensions();
	Some(iced::widget::image::Handle::from_rgba(
		width,
		height,
		decoded.into_raw(),
	))
}

/// Shows what is known of the search in the directories at once, and asks
/// them once typing pauses.
fn query_changed(state: &mut State) -> Task<Message> {
	let people = &mut state.people;
	people.search_generation += 1;
	if !people.searches_directory() {
		for book in &mut people.books {
			book.directory.clear();
			book.searching = false;
			book.directory_problem = None;
		}
		return Task::none();
	}
	let query = people.directory_query();
	for book in people.books.iter_mut().filter(|book| book.may_search()) {
		book.show_seen(&query);
	}
	if !people.live {
		return Task::none();
	}
	let generation = people.search_generation;
	blocking::run(move || std::thread::sleep(SEARCH_DELAY))
		.map(move |()| Message::People(Action::SearchDue(generation)))
}

/// Asks each account's directory about the current search.
fn search(state: &mut State) -> Task<Message> {
	if !state.people.live || !state.people.searches_directory() {
		return Task::none();
	}
	let generation = state.people.search_generation;
	let query = state.people.directory_query();
	let settings = state.config.calendar.clone();
	let mut tasks = Vec::new();
	for book in state.people.books.iter_mut().filter(|b| b.may_search()) {
		book.searching = true;
		let (login, query, settings) = (book.login.clone(), query.clone(), settings.clone());
		let account = login.label.clone();
		tasks.push(
			blocking::run(move || {
				let token = accounts::token(&settings, &login).map_err(Problem::sign_in)?;
				api::search_directory(&token, &query)
			})
			.map(move |found| {
				Message::People(Action::DirectoryFound(generation, account.clone(), found))
			}),
		);
	}
	Task::batch(tasks)
}

/// Runs `work` as the panel's account, turning the result into a message.
fn as_account<T: Send + 'static>(
	state: &State,
	login: Login,
	work: impl FnOnce(&str) -> Result<T, Problem> + Send + 'static,
	done: impl Fn(String, Result<T, Problem>) -> Action + Send + 'static,
) -> Task<Message> {
	let settings = state.config.calendar.clone();
	let account = login.label.clone();
	blocking::run(move || {
		let token = accounts::token(&settings, &login).map_err(Problem::sign_in)?;
		work(&token)
	})
	.map(move |result| Message::People(done(account.clone(), result)))
}

pub fn update(state: &mut State, action: Action) -> Task<Message> {
	match action {
		Action::PhotosFetched(found) => {
			for (url, picture) in found {
				let photo = picture.map_or(Photo::Missing, Photo::Ready);
				state.people.photos.insert(url, photo);
			}
			Task::none()
		}
		Action::FilterChosen(filter) => {
			let people = &mut state.people;
			if people.filter != filter {
				people.label_tool = None;
			}
			people.filter = filter;
			people.more = 0;
			// The directories have no favorites or labels; going back to
			// everyone searches them again.
			Task::batch([query_changed(state), fetch_photos(state)])
		}
		Action::StarToggled(account, resource) => star(state, account, resource),
		Action::Starred(account, resource, result) => starred(state, account, resource, result),
		Action::NoticeDismissed => {
			state.people.notice = None;
			Task::none()
		}
		Action::RenameLabel => {
			if let Some(name) = state.people.filter.label() {
				state.people.label_tool = Some(LabelTool::Renaming(name.to_owned()));
			}
			Task::none()
		}
		Action::LabelNameEdited(name) => {
			if let Some(LabelTool::Renaming(typed)) = &mut state.people.label_tool {
				*typed = name;
			}
			Task::none()
		}
		Action::RenameLabelSubmitted => rename_label(state),
		Action::LabelRenamed(account, resource, result) => {
			let renamed = match result {
				Ok(group) => {
					if let Some(book) = state.people.book_mut(&account) {
						book.rename_group(&resource, &group.name);
					}
					state.people.filter = Filter::Label(group.name);
					true
				}
				Err(problem) => {
					state.people.notice = Some(problem);
					false
				}
			};
			label_answered(state);
			if renamed {
				persist(state)
			} else {
				Task::none()
			}
		}
		Action::DeleteLabel => {
			if state.people.filter.label().is_some() {
				state.people.label_tool = Some(LabelTool::Deleting);
			}
			Task::none()
		}
		Action::DeleteLabelConfirmed => delete_label(state),
		Action::LabelDeleted(account, resource, result) => {
			match result {
				Ok(()) => {
					if let Some(book) = state.people.book_mut(&account) {
						book.remove_group(&resource);
					}
					if let Some(draft) = &mut state.people.draft
						&& draft.account == account
					{
						draft.labels.retain(|label| *label != resource);
					}
				}
				Err(problem) => state.people.notice = Some(problem),
			}
			if !label_answered(state) {
				return Task::none();
			}
			let still_there = state.people.filter.label().is_some_and(|name| {
				state
					.people
					.books
					.iter()
					.any(|b| b.group_named(name).is_some())
			});
			if !still_there {
				state.people.filter = Filter::All;
			}
			// Google took the label off its contacts, which changes them: the
			// next edit has to start from how they are now.
			Task::batch([persist(state), refresh(state)])
		}
		Action::LabelToolClosed => {
			if !matches!(state.people.label_tool, Some(LabelTool::Working(_))) {
				state.people.label_tool = None;
			}
			Task::none()
		}
		Action::GuestSearchDue(generation, query) => {
			if generation != state.people.guest_generation {
				return Task::none();
			}
			let settings = state.config.calendar.clone();
			let mut tasks = Vec::new();
			for book in state.people.books.iter().filter(|b| b.may_search()) {
				let (login, query, settings) =
					(book.login.clone(), query.clone(), settings.clone());
				let account = login.label.clone();
				tasks.push(
					blocking::run(move || {
						let token = accounts::token(&settings, &login).map_err(Problem::sign_in)?;
						api::search_directory(&token, &query)
					})
					.map(move |found| {
						Message::People(Action::GuestsFound(generation, account.clone(), found))
					}),
				);
			}
			Task::batch(tasks)
		}
		// A late answer still teaches us who exists, so it isn't thrown away.
		Action::GuestsFound(_, account, result) => {
			let Some(book) = state.people.book_mut(&account) else {
				return Task::none();
			};
			match result {
				Ok(api::Directory::Found(people)) => book.remember(&parse_all(people, &[])),
				Ok(api::Directory::None) => {
					book.no_directory = true;
					book.directory_seen.clear();
				}
				// The picker still has contacts, and takes any typed address.
				Err(problem) => {
					log::warn!("could not search the directory for guests: {problem:?}");
					return Task::none();
				}
			}
			persist(state)
		}
		Action::Refresh => refresh(state),
		Action::Listed(generation, logins) => {
			if generation != state.people.generation {
				return Task::none();
			}
			state.people.listing = false;
			// Not knowing who is signed in is no reason to drop anyone.
			let Ok(logins) = logins else {
				return Task::none();
			};
			let mut tasks = Vec::new();
			let mut books = Vec::new();
			for login in logins {
				// Offline, the calendar's account can't say what its address
				// is. It is still the one that was cached under that address.
				let mut book = state
					.people
					.books
					.iter()
					.position(|book| {
						book.login == login || (login.is_unidentified() && book.login.is_primary())
					})
					.map(|at| state.people.books.remove(at))
					.unwrap_or_else(|| Book::new(login));
				book.loading = true;
				let login = book.login.clone();
				let settings = state.config.calendar.clone();
				let account = login.label.clone();
				tasks.push(
					blocking::run(move || load(settings, &login)).map(move |result| {
						Message::People(Action::Loaded(generation, account.clone(), result))
					}),
				);
				books.push(book);
			}
			// Whatever is left over is no longer signed in.
			if !state.people.books.is_empty() {
				state.people.books = books;
				tasks.push(persist(state));
			} else {
				state.people.books = books;
			}
			if let Some(account) = &state.people.account
				&& !state.people.books.iter().any(|b| b.account() == account)
			{
				state.people.account = None;
			}
			tasks.push(search(state));
			Task::batch(tasks)
		}
		Action::Loaded(generation, account, result) => {
			if generation != state.people.generation {
				return Task::none();
			}
			let Some(book) = state.people.book_mut(&account) else {
				return Task::none();
			};
			book.loading = false;
			// A failure leaves the cached contacts on show, with the reason.
			let fetched = result.is_ok();
			match result {
				Ok((people, groups)) => book.loaded(people, groups),
				Err(problem) => book.problem = Some(problem),
			}
			// An open contact with nothing to lose follows what was loaded, so
			// the next save is against the latest version.
			let fresh = state.people.draft.as_ref().and_then(|draft| {
				let same = draft.account == account && !draft.read_only && !draft.dirty();
				same.then(|| {
					let book = state.people.books.iter().find(|b| b.account() == account)?;
					let contact = book
						.contacts
						.iter()
						.find(|c| c.resource == draft.contact.resource)?;
					(contact.person() != draft.contact.person())
						.then(|| Draft::new(&book.login, contact, false))
				})?
			});
			if fresh.is_some() {
				state.people.draft = fresh;
			}
			let pictures = fetch_photos(state);
			if fetched {
				Task::batch([persist(state), pictures])
			} else {
				pictures
			}
		}
		Action::QueryChanged(query) => {
			state.people.query = query;
			state.people.more = 0;
			Task::batch([query_changed(state), fetch_photos(state)])
		}
		Action::SearchDue(generation) => {
			if generation == state.people.search_generation {
				search(state)
			} else {
				Task::none()
			}
		}
		Action::DirectoryFound(generation, account, result) => {
			if generation != state.people.search_generation {
				return Task::none();
			}
			let Some(book) = state.people.book_mut(&account) else {
				return Task::none();
			};
			book.searching = false;
			book.directory_problem = None;
			match result {
				Ok(api::Directory::Found(people)) => book.show_found(parse_all(people, &[])),
				Ok(api::Directory::None) => {
					book.no_directory = true;
					book.directory.clear();
					book.directory_seen.clear();
				}
				Err(problem) => {
					book.directory_problem = Some(problem);
					return Task::none();
				}
			}
			Task::batch([persist(state), fetch_photos(state)])
		}
		Action::AccountChosen(account) => {
			let people = &mut state.people;
			people.account = account;
			people.more = 0;
			// A label only the hidden account has can't narrow the list.
			let gone = people.filter.label().is_some_and(|name| {
				!people
					.labels()
					.iter()
					.any(|l| l.name.eq_ignore_ascii_case(name))
			});
			if gone {
				people.filter = Filter::All;
				people.label_tool = None;
			}
			fetch_photos(state)
		}
		Action::ShowMore => {
			state.people.more += 1;
			fetch_photos(state)
		}
		Action::Open(target) => {
			go(state, Next::Open(target));
			fetch_photos(state)
		}
		Action::Close => {
			go(state, Next::Close);
			Task::none()
		}
		Action::Discard => {
			if let Some(next) = state.people.draft.as_mut().and_then(|d| d.pending.take()) {
				follow(state, next);
			}
			Task::none()
		}
		Action::KeepEditing => {
			if let Some(draft) = &mut state.people.draft {
				draft.pending = None;
			}
			Task::none()
		}
		Action::Revert => {
			if let Some(draft) = &state.people.draft {
				let reverted = Draft::new(&draft.login, &draft.contact, draft.read_only);
				state.people.draft = Some(reverted);
			}
			Task::none()
		}
		Action::Save => save(state),
		Action::Saved(account, result) => {
			let Some(draft) = &mut state.people.draft else {
				return Task::none();
			};
			draft.saving = false;
			let same_account = draft.account == account;
			match result {
				Ok(person) => {
					let book = state.people.book_mut(&account);
					let was_loading = book.as_ref().is_some_and(|book| book.loading);
					let contact = book.and_then(|book| book.store(person));
					if let (Some(contact), Some(draft), true) =
						(contact, &state.people.draft, same_account)
					{
						let mut next = Draft::new(&draft.login, &contact, false);
						next.saved = true;
						state.people.draft = Some(next);
					}
					let saved = Task::batch([persist(state), fetch_photos(state)]);
					// A reload begun before this save would bring the old
					// version back, so start it over.
					if was_loading {
						return Task::batch([saved, refresh(state)]);
					}
					saved
				}
				Err(problem) => {
					draft.problem = Some(problem);
					Task::none()
				}
			}
		}
		Action::AddToContacts => {
			let Some(draft) = &mut state.people.draft else {
				return Task::none();
			};
			if draft.saving {
				return Task::none();
			}
			draft.saving = true;
			draft.problem = None;
			let body = draft.as_new_contact();
			let login = draft.login.clone();
			as_account(
				state,
				login,
				move |token| api::create(token, &body),
				Action::Added,
			)
		}
		Action::Added(account, result) => {
			let Some(draft) = &mut state.people.draft else {
				return Task::none();
			};
			draft.saving = false;
			match result {
				Ok(person) => {
					let Some(book) = state.people.book_mut(&account) else {
						return Task::none();
					};
					if let Some(contact) = book.store(person) {
						let mut next = Draft::new(&book.login, &contact, false);
						next.saved = true;
						state.people.draft = Some(next);
					}
					Task::batch([persist(state), fetch_photos(state)])
				}
				Err(problem) => {
					draft.problem = Some(problem);
					Task::none()
				}
			}
		}
		Action::NewLabelSubmitted => new_label(state),
		Action::LabelCreated(account, result) => {
			let group = match result {
				Ok(group) => Some(group),
				Err(problem) => {
					if let Some(draft) = &mut state.people.draft {
						draft.creating_label = false;
						draft.problem = Some(problem);
					}
					None
				}
			};
			if let Some(group) = group {
				if let Some(book) = state.people.book_mut(&account) {
					book.add_group(group.clone());
				}
				if let Some(draft) = &mut state.people.draft
					&& draft.account == account
				{
					draft.creating_label = false;
					draft.new_label.clear();
					draft.labels.push(group.resource);
				}
				return persist(state);
			}
			Task::none()
		}
		edit => {
			if let Some(draft) = &mut state.people.draft {
				apply_edit(draft, edit);
			}
			Task::none()
		}
	}
}

/// Goes straight to `next`, unless that would lose unsaved changes.
fn go(state: &mut State, next: Next) {
	if let Some(draft) = &mut state.people.draft {
		let same = matches!(&next, Next::Open(target)
            if target.directory == draft.read_only
                && target.account == draft.account
                && target.resource == draft.contact.resource);
		if draft.saving || same {
			return;
		}
		if draft.dirty() {
			draft.pending = Some(next);
			return;
		}
	}
	follow(state, next);
}

fn follow(state: &mut State, next: Next) {
	match next {
		Next::Open(target) => state.people.open(&target),
		Next::Close => state.people.draft = None,
	}
}

fn save(state: &mut State) -> Task<Message> {
	let Some(draft) = &mut state.people.draft else {
		return Task::none();
	};
	if draft.saving || !draft.dirty() {
		return Task::none();
	}
	// The star's answer changes the contact this save would be checked against.
	let (account, resource) = (draft.account.clone(), draft.contact.resource.clone());
	if state.people.is_starring(&account, &resource) {
		return Task::none();
	}
	let draft = state.people.draft.as_mut().expect("checked above");
	draft.saving = true;
	draft.saved = false;
	draft.problem = None;
	draft.pending = None;
	let (fields, body) = draft.patch();
	let resource = draft.contact.resource.clone();
	let login = draft.login.clone();
	as_account(
		state,
		login,
		move |token| api::update(token, &resource, &fields, &body),
		Action::Saved,
	)
}

/// Stars a saved contact, or unstars it, straight away as Google Contacts does.
fn star(state: &mut State, account: String, resource: String) -> Task<Message> {
	let people = &state.people;
	if !people.live
		|| people.is_starring(&account, &resource)
		|| people.is_saving(&account, &resource)
	{
		return Task::none();
	}
	let Some(book) = people.books.iter().find(|b| b.account() == account) else {
		return Task::none();
	};
	let Some(contact) = book.contact(&resource) else {
		return Task::none();
	};
	let starred = !contact.starred;
	let (fields, body) = contact.star_patch(starred);
	let login = book.login.clone();
	let people = &mut state.people;
	people.notice = None;
	people.starring.push(Starring {
		account,
		resource: resource.clone(),
		starred,
	});
	let sent = resource.clone();
	as_account(
		state,
		login,
		move |token| api::update(token, &sent, &fields, &body),
		move |account, result| Action::Starred(account, resource.clone(), result),
	)
}

/// Google answered a star with the contact as it now holds it.
fn starred(
	state: &mut State,
	account: String,
	resource: String,
	result: Result<Value, Problem>,
) -> Task<Message> {
	let people = &mut state.people;
	let asked = people
		.starring
		.iter()
		.position(|s| s.account == account && s.resource == resource)
		.map(|at| people.starring.remove(at));
	let person = match result {
		Ok(person) => person,
		Err(problem) => {
			let name = people
				.books
				.iter()
				.find(|b| b.account() == account)
				.and_then(|book| book.contact(&resource))
				.map_or_else(|| "the contact".to_owned(), |c| c.name.clone());
			let verb = if asked.is_some_and(|s| s.starred) {
				"add"
			} else {
				"remove"
			};
			let where_to = if verb == "add" { "to" } else { "from" };
			people.notice = Some(Problem {
				message: format!(
					"Could not {verb} {name} {where_to} favorites. {}",
					problem.message
				),
				reconnect: problem.reconnect,
			});
			return Task::none();
		}
	};
	let Some(book) = people.book_mut(&account) else {
		return Task::none();
	};
	let was_loading = book.loading;
	let login = book.login.clone();
	let Some(contact) = book.store(person) else {
		return Task::none();
	};
	// The open contact takes Google's version, keeping any changes made to
	// it meanwhile, so that its save is checked against the starred version.
	if let Some(draft) = &mut people.draft
		&& draft.account == account
		&& !draft.read_only
		&& draft.contact.resource == resource
	{
		if draft.dirty() {
			draft.edit = draft.edit.rebase(&contact);
		} else {
			let saved = draft.saved;
			let mut next = Draft::new(&login, &contact, false);
			next.saved = saved;
			*draft = next;
		}
	}
	let saved = persist(state);
	// A reload begun before the star would bring back the contact without it.
	if was_loading {
		return Task::batch([saved, refresh(state)]);
	}
	saved
}

/// The label the list is narrowed to, in each shown account that has it.
fn chosen_groups(state: &State) -> Vec<(Login, Group)> {
	let Some(name) = state.people.filter.label() else {
		return Vec::new();
	};
	state
		.people
		.shown_books()
		.filter_map(|book| Some((book.login.clone(), book.group_named(name)?.clone())))
		.collect()
}

/// Renames the chosen label in every shown account that has it, since the
/// list shows them as one.
fn rename_label(state: &mut State) -> Task<Message> {
	let Some(LabelTool::Renaming(typed)) = &state.people.label_tool else {
		return Task::none();
	};
	let name = typed.trim().to_owned();
	let groups = chosen_groups(state);
	if name.is_empty() || groups.is_empty() || !state.people.live {
		return Task::none();
	}
	if state.people.filter.label() == Some(name.as_str()) {
		state.people.label_tool = None;
		return Task::none();
	}
	state.people.notice = None;
	state.people.label_tool = Some(LabelTool::Working(groups.len()));
	let tasks: Vec<Task<Message>> = groups
		.into_iter()
		.map(|(login, group)| {
			let name = name.clone();
			let resource = group.resource.clone();
			as_account(
				state,
				login,
				move |token| api::rename_group(token, &group.resource, &name),
				move |account, result| Action::LabelRenamed(account, resource.clone(), result),
			)
		})
		.collect();
	Task::batch(tasks)
}

/// Deletes the chosen label from every shown account that has it. The
/// contacts stay.
fn delete_label(state: &mut State) -> Task<Message> {
	if state.people.label_tool != Some(LabelTool::Deleting) || !state.people.live {
		return Task::none();
	}
	let groups = chosen_groups(state);
	if groups.is_empty() {
		state.people.label_tool = None;
		return Task::none();
	}
	state.people.notice = None;
	state.people.label_tool = Some(LabelTool::Working(groups.len()));
	let tasks: Vec<Task<Message>> = groups
		.into_iter()
		.map(|(login, group)| {
			let resource = group.resource.clone();
			as_account(
				state,
				login,
				move |token| api::delete_group(token, &group.resource),
				move |account, result| Action::LabelDeleted(account, resource.clone(), result),
			)
		})
		.collect();
	Task::batch(tasks)
}

/// One account has answered about the label. Returns whether it was the last.
fn label_answered(state: &mut State) -> bool {
	match &mut state.people.label_tool {
		Some(LabelTool::Working(left)) if *left > 1 => {
			*left -= 1;
			false
		}
		_ => {
			state.people.label_tool = None;
			true
		}
	}
}

/// Selects the label named in the box, creating it if the account has none by
/// that name. Created straight away, as Google Contacts does, so that a failed
/// save has no half-made label to account for.
fn new_label(state: &mut State) -> Task<Message> {
	let Some(draft) = &state.people.draft else {
		return Task::none();
	};
	let name = draft.new_label.trim().to_owned();
	if name.is_empty() || draft.creating_label {
		return Task::none();
	}
	let existing = state
		.people
		.books
		.iter()
		.find(|book| book.account() == draft.account)
		.and_then(|book| book.group_named(&name))
		.map(|group| group.resource.clone());
	let login = draft.login.clone();
	let draft = state.people.draft.as_mut().expect("checked above");
	if let Some(resource) = existing {
		draft.choose_label(resource);
		return Task::none();
	}
	draft.creating_label = true;
	draft.problem = None;
	as_account(
		state,
		login,
		move |token| api::create_group(token, &name),
		Action::LabelCreated,
	)
}

fn apply_edit(draft: &mut Draft, edit: Action) {
	if draft.read_only {
		return;
	}
	draft.saved = false;
	draft.pending = None;
	match edit {
		Action::FieldEdited(field, value) => draft.set_field(field, value),
		Action::EntryEdited(list, index, value) => draft.set_entry(list, index, value),
		Action::EntryKindChosen(list, index, kind) => draft.set_kind(list, index, kind),
		Action::EntryAdded(list) => draft.add_entry(list),
		Action::EntryRemoved(list, index) => draft.remove_entry(list, index),
		Action::LabelToggled(resource) => draft.toggle_label(resource),
		Action::NotesEdited(action) => {
			let edits = action.is_edit();
			draft.notes.perform(action);
			if edits {
				draft.edit.notes = draft.notes.text();
			}
		}
		_ => {}
	}
}

#[cfg(test)]
mod tests;
