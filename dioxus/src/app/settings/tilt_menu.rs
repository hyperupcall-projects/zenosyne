//! Settings → Power button → the menu that holding it shows, drawn as it
//! appears. Tap a button, then what it should do.
use super::*;
use crate::app::quick_menu::picture;
use bottom_navigation::Tile;
use zenosyne_core::motion::Cue;
use zenosyne_core::tilt_menu::{self as menu, Tilt, Wait};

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
		sleep::InfoTitle {
			title: "Tilt menu",
			info: "Hold the power button and eight buttons appear. Tilt the phone so that the side and end nearest to one go down, and it opens at once. Or tap it. Keep the phone still to open Zenosyne as usual. Android does not tell apps when you let go of the power button, so keeping still is what counts.",
			sub: true,
		}
		label { class: "settings-field",
			span { "Show the tilt menu" }
			input {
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
				"settings-tilt-far",
				"How far to tilt",
				Tilt::ALL,
				settings.tilt,
				move |tilt| edit.call(TiltEdit::Tilt(tilt)),
			)}
			{preference_choice(
				"settings-tilt-wait",
				"Keep still for",
				Wait::ALL,
				settings.wait,
				move |wait| edit.call(TiltEdit::Wait(wait)),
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
			"Fitness Tracker. Row 2, left",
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
		assert!(!html.contains("tilt-button") && !html.contains("Keep still for"));
	}
}
