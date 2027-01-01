//! Settings → Phone preferences → Power button → the menu that holding it shows, drawn as it
//! appears. Tap a button, then what it should do.
use super::*;
use crate::app::quick_menu::picture;
use crate::fan::editor::Tile;
use zenosyne_core::motion::Cue;
use zenosyne_core::tilt_menu as menu;

/// Everything the button at `index` could do. The menu is only on the phone, so
/// what only the desktop has is left out.
fn choices(
	settings: &menu::TiltMenu,
	index: usize,
	calendar: &CalendarSettings,
) -> impl Iterator<Item = Tile<Choice>> {
	let tiles = Choice::all().map(|choice| Tile::of(choice, calendar));
	tiles.filter(|tile| !tile.away).map(move |mut tile| {
		if settings
			.place(tile.value)
			.is_some_and(|other| other != index)
		{
			tile.used = true;
			tile.label += ". Trades with the button that has it";
		}
		tile
	})
}

#[component]
pub(super) fn TiltMenu(config: Signal<Config>) -> Element {
	let (save, error) = use_preferences(config);
	let mut selected = use_signal(|| None::<usize>);
	let edit = use_callback(move |edit: TiltEdit| save.call(PreferenceChange::PowerMenu(edit)));
	let settings = config.read().mobile.power_menu.clone();
	let calendar = config.read().calendar.clone();
	let picked = selected().filter(|_| settings.on);
	rsx! {
		if picked.is_some() {
			crate::back::Back { undo: move |()| selected.set(None) }
		}
		div { class: "settings-field",
			div { class: "settings-title",
				label { r#for: "settings-tilt-menu", "Show the tilt menu" }
				Info {
					title: "Tilt menu",
					text: "Hold the power button to show eight shortcuts. Keep the phone tilted toward one until the ring around it is full, and it opens. You can also tap one.",
				}
			}
			input {
				id: "settings-tilt-menu",
				r#type: "checkbox",
				checked: settings.on,
				onchange: move |event| edit.call(TiltEdit::On(event.checked())),
			}
		}
		if settings.on {
			div { class: "tilt-menu", role: "group", aria_label: "The menu's buttons",
				for (index, choice) in settings.buttons.into_iter().enumerate() {
					button {
						key: "{index}", r#type: "button", class: "fan-choice tilt-button",
						aria_label: "{choice}. {menu::position(index)}",
						aria_pressed: (picked == Some(index)).to_string(),
						onclick: move |_| {
							let again = selected() == Some(index);
							selected.set((!again).then_some(index));
						},
						{picture(choice, &calendar)}
						span { class: "quick-name", "{choice.name()}" }
					}
				}
			}
			if let Some(index) = picked {
				div { class: "fan-picker",
					div { class: "fan-picker-head",
						span { "{menu::position(index)}: " strong { "{settings.buttons[index]}" } }
					}
					{bottom_navigation::tiles(
						"button",
						settings.buttons[index],
						choices(&settings, index, &calendar),
						move |choice| {
							edit.call(TiltEdit::Choose(index, choice));
							crate::motion::cue_on(Cue::Arrange, ".tilt-button[aria-pressed=\"true\"]");
						},
					)}
					p { class: "hint", "A dot marks what another button has. Choosing it trades the two." }
				}
			} else {
				p { class: "hint", "Tap a button to choose what it does." }
			}
			if settings.buttons != menu::USUAL {
				button {
					r#type: "button", class: "btn fan-reset",
					onclick: move |_| {
						selected.set(None);
						edit.call(TiltEdit::Reset);
					},
					"Put the usual buttons back"
				}
			}
			{preference_choice(
				"settings-tilt-sensitivity",
				"Rotation sensitivity",
				menu::Tilt::ALL,
				settings.tilt,
				move |value| edit.call(TiltEdit::Tilt(value)),
			)}
			{preference_choice(
				"settings-tilt-speed",
				"Opening speed",
				menu::Speed::ALL,
				settings.speed,
				move |value| edit.call(TiltEdit::Speed(value)),
			)}
		}
		if let Some(message) = error() {
			p { class: "error-text", role: "alert", "{message}" }
		}
	}
}

#[cfg(test)]
mod tests {
	use super::super::bottom_navigation::tests::{button, click, write};
	use super::*;
	use dioxus::html::{SerializedHtmlEventConverter, set_event_converter};
	use zenosyne_core::quick_menu::QuickAction;
	use zenosyne_core::tilt_menu::TiltMenu as Settings;

	fn app(settings: Settings) -> Element {
		let config = use_signal(move || {
			let mut config = Config::default();
			config.mobile.power_menu = settings;
			config
		});
		rsx! {
			section { class: "settings-section", TiltMenu { config } }
		}
	}

	#[test]
	fn the_eight_buttons_are_drawn_where_they_appear() {
		let mut dom = VirtualDom::new_with_props(app, Settings::default());
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		assert_eq!(html.matches("tilt-button").count(), menu::BUTTONS);
		let places: Vec<_> = [
			"Food Tracker. Row 1, left",
			"Habits. Row 1, right",
			"Cardio. Row 2, left",
			"Screen time. Row 4, right",
		]
		.map(|label| {
			html.find(label)
				.unwrap_or_else(|| panic!("{label}: {html}"))
		})
		.into();
		assert!(places.is_sorted());
		assert!(!html.contains("Put the usual buttons back"));
		assert!(!html.contains("fan-choices"), "nothing is picked out");
		write("tilt-menu", &html);
	}

	#[test]
	fn tapping_a_button_offers_everything_it_could_do() {
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let mut settings = Settings::default();
		settings.edit(TiltEdit::Choose(3, Choice::Add(QuickAction::Voice)));
		let mut dom = VirtualDom::new_with_props(app, settings);
		let edits = dom.rebuild_to_vec();
		let voice = button(&edits, "Record voice. Row 2, right");
		click(&mut dom, voice);
		let html = dioxus_ssr::render(&dom);
		let count = html.matches("class=\"fan-choice\"").count();
		let on_phone = |choice: &Choice| !matches!(choice, Choice::Open(page) if !page.on_phone());
		assert_eq!(count, Choice::all().filter(on_phone).count(), "{html}");
		assert_eq!(html.matches("data-used=\"true\"").count(), 7, "{html}");
		assert!(html.contains("<strong>Record voice</strong>"), "{html}");
		assert!(html.contains("Trades with the button that has it"));
		assert!(html.contains("Put the usual buttons back"));
		write("tilt-menu-picked", &html);
		// A second tap puts the choices away.
		click(&mut dom, voice);
		assert!(!dioxus_ssr::render(&dom).contains("fan-choices"));
	}

	#[test]
	fn a_menu_that_is_off_shows_only_its_switch() {
		let mut settings = Settings::default();
		settings.edit(TiltEdit::On(false));
		let mut dom = VirtualDom::new_with_props(app, settings);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		assert!(html.contains("Show the tilt menu"));
		assert!(!html.contains("tilt-button"));
		assert!(!html.contains("Opening speed"), "{html}");
	}

	#[test]
	fn how_far_to_tilt_and_how_soon_it_opens_are_under_the_menu() {
		let mut settings = Settings::default();
		settings.edit(TiltEdit::Speed(menu::Speed::Fast));
		let mut dom = VirtualDom::new_with_props(app, settings);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		let places = ["tilt-button", "Rotation sensitivity", "Opening speed"]
			.map(|label| html.find(label).expect(label));
		assert!(places.is_sorted(), "{html}");
		for (id, chosen) in [
			("settings-tilt-sensitivity", "Medium"),
			("settings-tilt-speed", "Fast"),
		] {
			let (_, select) = html.split_once(&format!("id=\"{id}\"")).unwrap();
			let select = select.split_once("</select>").unwrap().0;
			assert_eq!(select.matches("<option").count(), 3, "{select}");
			assert!(
				select.contains(&format!("value=\"{chosen}\" selected")),
				"{select}"
			);
		}
	}
}
