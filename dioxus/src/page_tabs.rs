//! A page's title with its tabs beside it, on one line over a rule, as on the
//! desktop. Life, Travel and the task lists share it. How it gives way on a
//! narrow phone is up to `.page-tabs` in `navigation.css`.

use dioxus::prelude::*;
use zenosyne_core::theme::tab_icons::TabIcon;

pub(crate) struct Tab<T> {
	pub page: T,
	pub label: &'static str,
	pub icon: TabIcon,
	/// Marks a page with something that needs attention.
	pub dot: bool,
}

/// `label` names the set of tabs, and `end` is what follows them.
pub(crate) fn view<T: Copy + PartialEq + 'static>(
	title: Element,
	label: &'static str,
	tabs: impl IntoIterator<Item = Tab<T>>,
	shown: T,
	on_pick: impl FnMut(T) + Clone + 'static,
	end: Element,
) -> Element {
	rsx! {
		{title}
		{list(label, tabs, shown, false, on_pick)}
		{end}
	}
}

/// The tabs alone, for a form that has its title elsewhere.
pub(crate) fn list<T: Copy + PartialEq + 'static>(
	label: &'static str,
	tabs: impl IntoIterator<Item = Tab<T>>,
	shown: T,
	disabled: bool,
	on_pick: impl FnMut(T) + Clone + 'static,
) -> Element {
	rsx! {
		div { class: "page-tab-list", role: "tablist", aria_label: "{label}",
			for tab in tabs {
				button {
					key: "{tab.label}",
					class: "page-tab",
					r#type: "button",
					disabled,
					role: "tab",
					aria_selected: (tab.page == shown).to_string(),
					onclick: {
						let mut on_pick = on_pick.clone();
						move |_| on_pick(tab.page)
					},
					svg {
						width: "16", height: "16", view_box: "0 0 24 24",
						fill: "none", stroke: "currentColor", stroke_width: "2",
						stroke_linecap: "round", stroke_linejoin: "round",
						"aria-hidden": "true", "focusable": "false",
						for (index, shape) in tab.icon.picture().iter().enumerate() {
							path {
								class: zenosyne_core::motion::icon::Icon::Tab(tab.icon).class(index),
								// The Review check is drawn in, which goes by this.
								"pathLength": "1",
								d: crate::more_menu::svg_path(*shape),
							}
						}
					}
					// The hidden bold copy keeps the tab's width when it is chosen.
					span { class: "page-tab-label", "data-label": "{tab.label}", "{tab.label}" }
					if tab.dot {
						span { class: "page-tab-dot", role: "img", aria_label: "Needs attention" }
					}
				}
			}
		}
	}
}
