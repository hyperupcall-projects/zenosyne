use super::*;
use serde_json::json;

fn group() -> Group {
	Group {
		resource: "contactGroups/1".to_owned(),
		name: "Family".to_owned(),
	}
}

fn contact(resource: &str, name: &str, notes: &str, groups: &[Group]) -> Contact {
	Contact::parse(
		json!({
			"resourceName": resource,
			"etag": "e1",
			"names": [{ "displayName": name, "givenName": name }],
			"emailAddresses": [{ "value": format!("{name}@example.org"), "type": "work" }],
			"biographies": [{ "value": notes }],
			"memberships": groups.iter().map(|group| json!({
				"contactGroupMembership": { "contactGroupResourceName": group.resource }
			})).collect::<Vec<_>>(),
		}),
		groups,
	)
	.unwrap()
}

fn store() -> Store {
	let mut book = Book::idle(Login::primary("me@csumb.edu"));
	book.groups = vec![group()];
	book.contacts = vec![
		contact("people/1", "Ada", "Likes tea", &[group()]),
		contact("people/2", "Grace", "", &[]),
	];
	book.directory = vec![contact("people/3", "Hedy", "", &[])];
	Store {
		books: vec![book],
		..Store::default()
	}
}

fn target(resource: &str, directory: bool) -> Target {
	Target {
		account: "me@csumb.edu".to_owned(),
		resource: resource.to_owned(),
		directory,
	}
}

#[derive(Props, Clone)]
struct HarnessProps {
	setup: fn(&mut Store),
}

impl PartialEq for HarnessProps {
	fn eq(&self, _: &Self) -> bool {
		false
	}
}

#[allow(non_snake_case)]
fn Harness(props: HarnessProps) -> Element {
	let store = use_signal(|| {
		let mut store = store();
		(props.setup)(&mut store);
		store
	});
	let connecting = use_signal(|| false);
	rsx! {
		PeoplePage {
			store,
			settings: CalendarSettings::default(),
			connecting,
			on_reconnect: |_| {},
		}
	}
}

fn render(setup: fn(&mut Store)) -> String {
	let mut dom = VirtualDom::new_with_props(Harness, HarnessProps { setup });
	dom.rebuild_in_place();
	dioxus_ssr::render(&dom)
}

/// `ZENOSYNE_PEOPLE_PREVIEW=<dir>` saves what is shown as a page to look at.
fn preview(name: &str, html: &str) {
	let Ok(directory) = std::env::var("ZENOSYNE_PEOPLE_PREVIEW") else {
		return;
	};
	for theme in ["light", "dark"] {
		std::fs::write(
			std::path::Path::new(&directory).join(format!("{name}-{theme}.html")),
			format!(
				"<!doctype html><html data-theme=\"{theme}\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style><body><div class=\"app\">{html}</div></body></html>",
				crate::style::preview_css()
			),
		)
		.unwrap();
	}
}

#[track_caller]
fn assert_shows(html: &str, wanted: &[&str]) {
	for text in wanted {
		assert!(html.contains(text), "missing {text:?} in {html}");
	}
}

#[test]
fn every_contact_sits_under_its_account() {
	let html = render(|_| {});
	assert_shows(&html, &["me@csumb.edu", "Ada", "Family", "Grace"]);
	assert!(
		!html.contains("modal-backdrop"),
		"a page of its own: {html}"
	);
	preview("people", &html);
	assert!(!html.contains("Hedy"), "the directory waits for a search");
}

#[test]
fn a_search_narrows_to_notes_and_shows_the_directory() {
	let html = render(|store| {
		store.set_query("tea".to_owned());
		// The directory answer, as Google would send it.
		store.books[0].directory = vec![contact("people/3", "Hedy", "", &[])];
	});
	assert_shows(
		&html,
		&["Ada", "Notes: Likes tea", "csumb.edu directory", "Hedy"],
	);
	assert!(!html.contains("Grace"));
}

#[test]
fn an_open_contact_renders_its_account_and_notes() {
	let html = render(|store| store.go(Next::Open(target("people/1", false))));
	assert_shows(&html, &["Saved in me@csumb.edu", "Likes tea"]);
	assert_shows(&html, &[r#"data-open="true""#]);
	preview("person", &html);
}

#[test]
fn a_directory_entry_offers_a_copy_rather_than_an_editor() {
	let html = render(|store| store.go(Next::Open(target("people/3", true))));
	assert_shows(
		&html,
		&["In the directory of me@csumb.edu", "Add to your contacts"],
	);
	assert!(!html.contains("First name"));
	assert!(!html.contains("Undo changes"));
}

#[test]
fn a_problem_offers_signing_in_again() {
	let html = render(|store| {
		store.books[0].problem = Some(Problem::sign_in("Google sign-in expired"));
	});
	assert_shows(&html, &["Google sign-in expired"]);
}

#[test]
fn leaving_with_changes_asks_first() {
	let mut store = store();
	store.go(Next::Open(target("people/1", false)));
	store.change(Change::Field(Field::GivenName, "Augusta".to_owned()));
	store.go(Next::Open(target("people/2", false)));
	let open = store.open.as_ref().unwrap();
	assert_eq!(open.edit.contact.resource, "people/1");
	assert!(open.pending.is_some());
	store.discard();
	assert_eq!(
		store.open.as_ref().unwrap().edit.contact.resource,
		"people/2"
	);

	store.change(Change::Notes("New".to_owned()));
	store.go(Next::Close);
	store.keep_editing();
	assert!(store.open.as_ref().unwrap().pending.is_none());
	store.revert();
	assert!(!store.open.as_ref().unwrap().edit.dirty());
	store.go(Next::Close);
	assert!(store.open.is_none());
}

#[test]
fn a_save_sends_only_what_changed_and_takes_googles_answer() {
	let mut store = store();
	store.go(Next::Open(target("people/1", false)));
	store.change(Change::Notes("Likes coffee".to_owned()));
	let Some(Call::Save { fields, body, .. }) = store.begin_save() else {
		panic!("a changed contact is saved");
	};
	assert_eq!(fields, ["biographies"]);
	assert_eq!(body["biographies"][0]["value"], "Likes coffee");
	assert!(store.begin_save().is_none(), "one save at a time");

	let mut returned = store.open.as_ref().unwrap().edit.contact.person().clone();
	returned["biographies"] = json!([{ "value": "Likes coffee" }]);
	returned["etag"] = json!("e2");
	assert!(store.stored("me@csumb.edu", Ok(returned)));
	let open = store.open.as_ref().unwrap();
	assert!(open.saved && !open.saving && !open.edit.dirty());
	assert_eq!(store.books[0].contacts[0].notes, "Likes coffee");
}

#[test]
fn a_failed_save_keeps_the_edit() {
	let mut store = store();
	store.go(Next::Open(target("people/1", false)));
	store.change(Change::Field(Field::Company, "Analytical".to_owned()));
	assert!(store.begin_save().is_some());
	assert!(!store.stored("me@csumb.edu", Err(Problem::other("offline"))));
	let open = store.open.as_ref().unwrap();
	assert!(open.edit.dirty() && !open.saving);
	assert_eq!(open.problem.as_ref().unwrap().message, "offline");
}

#[test]
fn a_typed_label_is_chosen_if_it_exists_and_created_if_not() {
	let mut store = store();
	store.go(Next::Open(target("people/2", false)));
	store.change(Change::Field(Field::NewLabel, "family".to_owned()));
	assert!(store.begin_label().is_none());
	assert_eq!(
		store.open.as_ref().unwrap().edit.labels,
		["contactGroups/1"]
	);

	store.change(Change::Field(Field::NewLabel, "Work".to_owned()));
	assert!(matches!(store.begin_label(), Some(Call::Label { name, .. }) if name == "Work"));
	let work = Group {
		resource: "contactGroups/2".to_owned(),
		name: "Work".to_owned(),
	};
	assert!(store.label_created("me@csumb.edu", Ok(work)));
	let open = store.open.as_ref().unwrap();
	assert_eq!(open.edit.labels, ["contactGroups/1", "contactGroups/2"]);
	assert!(open.edit.new_label.is_empty() && !open.creating_label);
	assert_eq!(store.books[0].groups.len(), 2);
}

#[test]
fn a_directory_answer_from_an_old_search_is_ignored() {
	let mut store = store();
	let first = store.set_query("he".to_owned()).unwrap();
	let second = store.set_query("hed".to_owned()).unwrap();
	assert!(store.begin_search(first).is_empty());
	assert_eq!(store.begin_search(second).len(), 1);
	let hedy = json!({ "resourceName": "people/3", "names": [{ "displayName": "Hedy" }] });
	assert!(!store.found(first, "me@csumb.edu", Ok(Directory::Found(vec![]))));
	assert!(store.found(second, "me@csumb.edu", Ok(Directory::Found(vec![hedy]))));
	assert_eq!(store.books[0].directory[0].name, "Hedy");
	assert!(!store.books[0].searching);
	// Clearing the search empties the directory section.
	assert!(store.set_query("h".to_owned()).is_none());
	assert!(store.books[0].directory.is_empty());
}

/// Ada, starred as Google would return her.
fn starred_ada() -> Value {
	let mut ada = contact("people/1", "Ada", "Likes tea", &[group()])
		.person()
		.clone();
	ada["etag"] = json!("e2");
	ada["memberships"]
		.as_array_mut()
		.unwrap()
		.push(json!({ "contactGroupMembership": { "contactGroupResourceName": shared::STARRED } }));
	ada["photos"] =
		json!([{ "url": "https://g/ada", "metadata": { "source": { "type": "PROFILE" } } }]);
	ada
}

#[test]
fn favorites_come_first_with_pictures_and_stars() {
	let html = render(|store| {
		let ada = starred_ada();
		store.books[0].store(ada);
	});
	assert_shows(
		&html,
		&[
			"Favorites",
			"★ Favorites",
			r#"src="https://g/ada""#,
			"people-avatar",
			r#"aria-label="Remove Ada from favorites""#,
			r#"aria-label="Add Grace to favorites""#,
			">G<",
		],
	);
	let favorites = html
		.find("Favorites </h4>")
		.or(html.find("Favorites <"))
		.unwrap();
	assert!(html.find("Ada").unwrap() > favorites);
}

#[test]
fn a_star_is_sent_alone_and_googles_answer_keeps_an_open_edit() {
	let mut store = store();
	store.go(Next::Open(target("people/1", false)));
	store.change(Change::Field(Field::GivenName, "Augusta".to_owned()));
	let Some(Call::Star { fields, body, .. }) = store.begin_star("me@csumb.edu", "people/1") else {
		panic!("a saved contact can be starred");
	};
	assert_eq!(fields, ["memberships"]);
	assert!(body.get("names").is_none());
	assert!(
		store.begin_star("me@csumb.edu", "people/1").is_none(),
		"one at a time"
	);
	let ada = store.books[0].contacts[0].clone();
	assert!(store.is_starred("me@csumb.edu", &ada) && !ada.starred);
	assert!(store.begin_save().is_none(), "the save waits for the star");

	assert!(store.starred("me@csumb.edu", "people/1", Ok(starred_ada())));
	assert!(store.books[0].contacts[0].starred);
	let open = store.open.as_ref().unwrap();
	assert_eq!(open.edit.given, "Augusta");
	let Some(Call::Save { fields, body, .. }) = store.begin_save() else {
		panic!("the edit is still there to save");
	};
	assert_eq!(fields, ["names"]);
	assert_eq!(body["etag"], "e2");
}

#[test]
fn a_failed_star_says_why() {
	let mut store = store();
	assert!(store.begin_star("me@csumb.edu", "people/2").is_some());
	assert!(!store.starred("me@csumb.edu", "people/2", Err(Problem::other("offline"))));
	let grace = store.books[0].contacts[1].clone();
	assert!(!store.is_starred("me@csumb.edu", &grace));
	assert_eq!(
		store.notice.as_ref().unwrap().message,
		"Could not add Grace to favorites. offline"
	);
}

#[test]
fn favorites_and_labels_narrow_the_list_without_the_directory() {
	let mut store = store();
	assert!(store.set_query("hed".to_owned()).is_some());
	assert!(store.searches_directory());
	assert!(store.choose_filter(Filter::Favorites).is_none());
	assert!(store.books[0].directory.is_empty());
	store.books[0].store(starred_ada());
	store.set_query(String::new());
	let shown: Vec<String> = store
		.visible(&store.books[0])
		.iter()
		.map(|c| c.name.clone())
		.collect();
	assert_eq!(shown, ["Ada"]);
	store.choose_filter(Filter::Label("family".to_owned()));
	assert_eq!(store.visible(&store.books[0]).len(), 1);
	store.choose_filter(Filter::All);
	assert_eq!(store.total(), 2);
	store.set_query("is:starred".to_owned());
	assert_eq!(store.total(), 1);
}

#[test]
fn a_label_is_renamed_and_deleted_in_every_account_that_has_it() {
	let mut store = store();
	store.choose_filter(Filter::Label("Family".to_owned()));
	let html = {
		let mut dom = VirtualDom::new_with_props(
			Harness,
			HarnessProps {
				setup: |store| {
					store.choose_filter(Filter::Label("Family".to_owned()));
				},
			},
		);
		dom.rebuild_in_place();
		dioxus_ssr::render(&dom)
	};
	assert_shows(&html, &["Label: Family", "Rename", "Delete label"]);
	assert!(!html.contains("Grace"));

	store.start_rename();
	store.type_label_name("Relatives".to_owned());
	let calls = store.begin_rename();
	assert!(matches!(
		calls.as_slice(),
		[Call::RenameLabel { resource, name, .. }] if resource == "contactGroups/1" && name == "Relatives"
	));
	assert_eq!(store.label_tool, Some(LabelTool::Working(1)));
	let relatives = Group {
		resource: "contactGroups/1".to_owned(),
		name: "Relatives".to_owned(),
	};
	assert!(store.renamed("me@csumb.edu", "contactGroups/1", Ok(relatives)));
	assert_eq!(store.filter, Filter::Label("Relatives".to_owned()));
	assert_eq!(store.books[0].contacts[0].labels, ["Relatives"]);
	assert!(store.label_tool.is_none());

	store.start_delete();
	let calls = store.begin_delete();
	assert_eq!(calls.len(), 1);
	assert!(store.deleted("me@csumb.edu", "contactGroups/1", Ok(())));
	assert_eq!(store.filter, Filter::All);
	assert!(store.books[0].groups.is_empty());
	assert!(store.books[0].contacts[0].labels.is_empty());
}

#[test]
fn signing_in_keeps_the_cached_contacts_of_the_same_account() {
	let mut store = store();
	let generation = store.begin_refresh();
	// Offline, the account can't be named, but it is still the same one.
	let to_load = store.listed(generation, vec![Login::unidentified()]);
	assert_eq!(to_load.len(), 1);
	assert_eq!(store.books[0].contacts.len(), 2);
	assert!(store.books[0].loading);
	assert!(!store.loaded(generation, "me@csumb.edu", Err(Problem::other("offline"))));
	assert_eq!(store.books[0].contacts.len(), 2);
	assert!(!store.books[0].loading);

	let generation = store.begin_refresh();
	assert!(store.listed(generation, Vec::new()).is_empty());
	assert!(store.books.is_empty());
}
