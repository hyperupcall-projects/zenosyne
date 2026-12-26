//! A question about something just done, asked from the bottom of the screen:
//! its answers in one card, and Cancel in another under it.
use crate::back::Back;
use dioxus::prelude::*;

/// Asks `title`, and answers with the place of the choice pressed. Cancel, or
/// a tap outside, leaves things as they were.
#[component]
pub fn ChoiceSheet(
	title: String,
	hint: Option<String>,
	choices: Vec<String>,
	on_choose: EventHandler<usize>,
	on_cancel: EventHandler<()>,
) -> Element {
	rsx! {
		div {
			class: "modal-backdrop choice-backdrop",
			onclick: move |event| {
				// It can be asked from inside another sheet, which closes on a
				// tap outside too.
				event.stop_propagation();
				on_cancel.call(());
			},
			Back { undo: on_cancel }
			div {
				class: "choice-sheet",
				role: "dialog",
				aria_modal: "true",
				aria_label: "{title}",
				onclick: move |event| event.stop_propagation(),
				div { class: "modal choice-card",
					h2 { class: "modal-title", "{title}" }
					if let Some(hint) = hint {
						p { class: "hint", "{hint}" }
					}
					div { class: "choice-list",
						for (index, label) in choices.into_iter().enumerate() {
							button {
								key: "{index}",
								class: "choice-row",
								r#type: "button",
								onclick: move |_| on_choose.call(index),
								span { "{label}" }
								span { class: "choice-go", aria_hidden: "true", "›" }
							}
						}
					}
				}
				button {
					class: "btn choice-cancel",
					r#type: "button",
					onclick: move |_| on_cancel.call(()),
					"Cancel"
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_question_shows_only_its_title_and_choices_with_cancel_apart() {
		fn app() -> Element {
			rsx! {
				ChoiceSheet {
					title: "Apply this change to…",
					choices: vec!["This event".to_owned(), "All events".to_owned()],
					on_choose: |_| {},
					on_cancel: |_| {},
				}
			}
		}
		let mut dom = VirtualDom::new(app);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		assert!(!html.contains("class=\"hint\""));
		let (card, cancel) = html.split_once("choice-cancel").unwrap();
		assert_eq!(card.matches("choice-row").count(), 2);
		assert!(!card.contains("Cancel"));
		assert!(cancel.contains("Cancel"));
	}
}
