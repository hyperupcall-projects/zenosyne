//! The title at the top of Cardio, Food, Screen Time, Habits, Strength and Flow:
//! the picture that leads there from the quick menu, and what is in view.

use dioxus::prelude::*;
use zenosyne_core::quick_menu::Page;

/// `title` comes from [`Page::day_title`] or [`Page::tab_title`].
pub(crate) fn view(page: Page, title: String) -> Element {
	rsx! {
		h2 { class: "food-title",
			{crate::more_menu::layered_icon("page-title-icon", page.slug(), page.picture()(false))}
			"{title}"
		}
	}
}
