use super::*;
use dioxus::core::{AttributeValue, ElementId, Mutation, Mutations};
use dioxus::html::{
	PlatformEventData, SerializedHtmlEventConverter, SerializedMouseData, set_event_converter,
};
use std::{any::Any, rc::Rc};
use zenosyne_core::plus_menu::FoodBubble;

#[derive(Clone)]
struct Setup(Bubbles<FoodBubble>, crate::back::Steps);

fn app() -> Element {
	let Setup(bubbles, steps) = use_context::<Setup>();
	use_context_provider(|| steps);
	let mut bubbles = use_signal(|| bubbles);
	let tiles = FoodBubble::ALL.map(|bubble| Tile {
		value: bubble,
		name: bubble.name().to_owned(),
		label: bubble.label().to_owned(),
		picture: rsx! {},
		category: if bubble.adds() { "Add" } else { "Open" },
		used: false,
		away: false,
	});
	rsx! {
		PlusMenu::<FoodBubble> {
			bubbles: bubbles(),
			tiles: tiles.to_vec(),
			categories: vec!["Add", "Open"],
			on_edit: move |edit| {
				bubbles.write().edit(edit);
			},
		}
	}
}

struct Page {
	dom: VirtualDom,
	edits: Vec<Mutations>,
	steps: crate::back::Steps,
	/// What times the squash of what was changed.
	runtime: tokio::runtime::Runtime,
}

impl Page {
	fn new(bubbles: Bubbles<FoodBubble>) -> Self {
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let steps = crate::back::Steps::default();
		let mut dom = VirtualDom::new(app).with_root_context(Setup(bubbles, steps.clone()));
		let edits = vec![dom.rebuild_to_vec()];
		let runtime = tokio::runtime::Builder::new_current_thread()
			.enable_time()
			.build()
			.unwrap();
		Self {
			dom,
			edits,
			steps,
			runtime,
		}
	}

	fn html(&self) -> String {
		dioxus_ssr::render(&self.dom)
	}

	/// Presses what was last labelled `label`.
	fn press(&mut self, label: &str) {
		let edits = self.edits.iter().flat_map(|edits| &edits.edits);
		let button = edits.rev().find_map(|edit| match edit {
			Mutation::SetAttribute {
				name: "aria-label",
				value: AttributeValue::Text(text),
				id,
				..
			} if text == label => Some(*id),
			_ => None,
		});
		self.click(button.unwrap_or_else(|| panic!("{label}: {}", self.html())));
	}

	fn click(&mut self, button: ElementId) {
		let _inside = self.runtime.enter();
		let data = PlatformEventData::new(Box::<SerializedMouseData>::default());
		let event = dioxus::core::Event::new(Rc::new(data) as Rc<dyn Any>, true);
		self.dom.runtime().handle_event("click", event, button);
		self.edits.push(self.dom.render_immediate_to_vec());
	}

	fn assert_bubbles(&self, labels: &[&str]) {
		let html = self.html();
		assert_eq!(
			html.matches(r#"class="fan-circle""#).count(),
			labels.len(),
			"{html}"
		);
		for label in labels {
			assert!(html.contains(&format!("aria-label=\"{label}\"")), "{label}");
		}
		assert!(!html.contains(r#"role="dialog""#), "the sheet closed");
	}
}

#[test]
fn a_bubble_is_given_something_else_to_do_and_trades_with_the_one_that_did_it() {
	let mut page = Page::new(Bubbles::default());
	assert!(!page.html().contains(footer::RESET_NAVIGATION));
	page.press("Voice. Rung 1, bubble 1");
	let html = page.html();
	assert!(html.contains("Choose button</h2>"), "{html}");
	assert_eq!(html.matches(r#"class="fan-choice""#).count(), 10, "{html}");
	assert_eq!(html.matches(r#"data-used="true""#).count(), 4, "{html}");
	page.press("Glass of water");
	page.assert_bubbles(&[
		"Glass of water. Rung 1, bubble 1",
		"Picture. Rung 1, bubble 2",
		"Add Recipe. Rung 1, bubble 3",
		"Add manually. Rung 1, bubble 4",
		"Upload. Rung 2, bubble 1",
	]);
	assert_eq!(page.html().matches(r#"data-changed="true""#).count(), 1);

	page.press("Upload. Rung 2, bubble 1");
	page.press("Picture. Trades with the bubble that has it");
	page.assert_bubbles(&[
		"Glass of water. Rung 1, bubble 1",
		"Upload. Rung 1, bubble 2",
		"Add Recipe. Rung 1, bubble 3",
		"Add manually. Rung 1, bubble 4",
		"Picture. Rung 2, bubble 1",
	]);
}

#[test]
fn bubbles_are_added_once_chosen_and_taken_away() {
	let mut page = Page::new(Bubbles::new([vec![FoodBubble::Voice]]));
	page.press("Add a rung");
	let html = page.html();
	assert!(!html.contains(">Remove<"), "there is nothing yet: {html}");
	assert_eq!(html.matches(r#"class="fan-circle""#).count(), 1);
	// Changing one's mind adds nothing.
	assert!(!page.steps.is_empty());
	page.dom.in_runtime(|| page.steps.press());
	page.dom.render_immediate_to_vec();
	page.assert_bubbles(&["Voice. Rung 1, bubble 1"]);
	assert!(page.steps.is_empty());

	page.press("Add a rung");
	page.press("Fasting timer");
	page.press("Add a bubble to rung 1");
	page.press("Search foods");
	page.assert_bubbles(&[
		"Voice. Rung 1, bubble 1",
		"Search foods. Rung 1, bubble 2",
		"Fasting timer. Rung 2, bubble 1",
	]);
	page.press("Voice. Rung 1, bubble 1");
	let remove = page.edits.last().unwrap().edits.iter();
	// It is the only button with a switch for being off.
	let remove = remove.filter_map(|edit| match edit {
		Mutation::SetAttribute {
			name: "disabled",
			id,
			..
		} => Some(*id),
		_ => None,
	});
	let remove = remove.last().unwrap();
	page.click(remove);
	page.assert_bubbles(&[
		"Search foods. Rung 1, bubble 1",
		"Fasting timer. Rung 2, bubble 1",
	]);
	assert!(page.html().contains(footer::RESET_NAVIGATION));
}

#[test]
fn the_only_bubble_cannot_be_removed_and_a_full_menu_has_no_room() {
	let mut page = Page::new(Bubbles::new([vec![FoodBubble::Voice]]));
	page.press("Voice. Rung 1, bubble 1");
	let html = page.html();
	let (before, _) = html.split_once(">Remove<").unwrap();
	let button = before.rsplit_once("<button").unwrap().1;
	assert!(button.contains("disabled"), "{button}");

	use FoodBubble::*;
	let page = Page::new(Bubbles::new([
		vec![Voice, Picture, Recipe, Manual],
		vec![Upload, Search, Water, NewFood],
		vec![Recipes, Fasting],
	]));
	let html = page.html();
	assert_eq!(html.matches("fan-adder").count(), 1, "{html}");
	assert!(html.contains("Add a bubble to rung 3"), "{html}");
}
