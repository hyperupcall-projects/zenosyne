//! Titles, which are one size everywhere (`titles.css`). A page, and a popup for a
//! place in the app, has the place's picture before its name. A popup that asks or
//! offers something, or is about one thing, has its words alone, and so does a
//! screen with a way back.

use dioxus::prelude::*;
use zenosyne_core::footer;
use zenosyne_core::quick_menu::Page;

use crate::back::Back;
use crate::food::widgets::{Icon, icon};

/// The title of a page. Cardio, Food and the others with a day in view have
/// `title` from [`Page::day_title`] or [`Page::tab_title`].
pub(crate) fn view(page: Page, title: impl std::fmt::Display) -> Element {
	rsx! {
		h2 { class: "page-title",
			{picture(page)}
			"{title}"
		}
	}
}

/// The picture of `page`, for the title of a page or popup.
pub(crate) fn picture(page: Page) -> Element {
	crate::more_menu::layered_icon("title-icon", page.slug(), page.picture()(false))
}

/// The same for the night.
pub(crate) fn sleep_picture() -> Element {
	crate::more_menu::layered_icon("title-icon", "sleep", footer::sleep(false))
}

/// The top of a screen that was opened from another: the way back, its title and
/// what else it offers.
#[component]
pub(crate) fn ScreenHead(
	title: String,
	on_back: EventHandler<()>,
	#[props(default)] actions: Option<Element>,
	/// Whether going back loses something that Back should ask about.
	#[props(default)]
	unsaved: bool,
) -> Element {
	rsx! {
		Back { undo: on_back, unsaved }
		header { class: "screen-head",
			button {
				class: "food-round",
				r#type: "button",
				title: "Back",
				aria_label: "Back",
				onclick: move |_| on_back.call(()),
				{icon(Icon::Back, 22)}
			}
			h2 { class: "screen-title", "{title}" }
			{actions}
		}
	}
}
