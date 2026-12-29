//! The bar of tabs under a tracker. Habits, Food, Cardio and Screen Time share
//! it, with a square button among the tabs in those that have something to add.
//! The stylesheet is in `food.css`.

use dioxus::prelude::*;
use zenosyne_core::theme::tab_icons::TabIcon;

use crate::fitness::moving;

/// What the button that adds is drawn with, for [`crate::fan::fan`] or alone.
pub(crate) const FAN: (&str, &str) = ("tracker-nav-fan", ADD);
pub(crate) const ADD: &str = "tracker-nav-add";
/// How big its plus is.
pub(crate) const PLUS: u32 = 24;

pub(crate) struct Tab<T> {
	pub page: T,
	pub label: &'static str,
	pub icon: TabIcon,
}

/// `label` names the tracker. `add` goes in the middle of the bar, with as much
/// room for the tabs on its left as for those on its right.
pub(crate) fn view<T: Copy + PartialEq + 'static>(
	label: &'static str,
	tabs: impl IntoIterator<Item = Tab<T>>,
	shown: T,
	add: Option<Element>,
	on_pick: impl FnMut(T) + Clone + 'static,
) -> Element {
	let mut left: Vec<Tab<T>> = tabs.into_iter().collect();
	let right = if add.is_some() {
		left.split_off(left.len() / 2)
	} else {
		Vec::new()
	};
	// Today is alone on its side in a bar of three.
	let wide = left.len() < right.len();
	let item = |tab: Tab<T>, wide: bool| {
		let mut on_pick = on_pick.clone();
		rsx! {
			button {
				key: "{tab.label}",
				class: if wide { "btn tracker-nav-item tracker-nav-wide" } else { "btn tracker-nav-item" },
				r#type: "button",
				aria_label: tab.label,
				aria_current: (tab.page == shown).then_some("page"),
				onclick: move |_| on_pick(tab.page),
				{moving(tab.icon, 20)}
				span { "{tab.label}" }
			}
		}
	};
	let left = left.into_iter().map(|tab| item(tab, wide));
	let right = right.into_iter().map(|tab| item(tab, false));
	rsx! {
		nav { class: "tracker-nav", aria_label: label,
			{left}
			{add}
			{right}
		}
	}
}
