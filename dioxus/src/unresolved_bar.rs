//! The bar above the day that names the tasks still to be dealt with.

use super::*;

/// Opens the Tasks list where a kind of unresolved task is dealt with. The
/// navigation provides it; without one, as in a preview, Resolve does nothing.
#[derive(Clone, Copy)]
pub(crate) struct ResolveTasks(pub Callback<UnresolvedKind>);

/// The list under Tasks that resolves `kind`.
pub(crate) fn resolving_tab(kind: UnresolvedKind) -> TaskTab {
	match kind {
		UnresolvedKind::Unfinished => TaskTab::Overdue,
		UnresolvedKind::Inbox => TaskTab::Inbox,
		UnresolvedKind::Unslotted => TaskTab::Today,
	}
}

/// "N unresolved tasks" over the grid, outlined in the color of the most
/// pressing kind. It opens into a row per kind, each with its count and a
/// way to resolve it.
#[component]
pub(crate) fn UnresolvedBar(summary: DaySummary) -> Element {
	let mut open = use_signal(|| false);
	let resolve = try_use_context::<ResolveTasks>();
	let headline = summary.headline();
	let Some(urgent) = summary.most_urgent() else {
		return rsx! {
			div { class: "unresolved", "data-urgency": "clear",
				div { class: "unresolved-bar", role: "status", "{headline}" }
			}
		};
	};
	let expanded = open();
	rsx! {
		div { class: "unresolved", "data-urgency": urgency_name(urgent), "data-open": expanded,
			button {
				class: "unresolved-bar",
				r#type: "button",
				aria_expanded: expanded.to_string(),
				onclick: move |_| open.toggle(),
				span { "{headline}" }
				svg {
					class: "unresolved-chevron",
					view_box: "0 0 16 16",
					"aria-hidden": "true",
					polyline { points: "6,4 10,8 6,12" }
				}
			}
			if expanded {
				div { class: "unresolved-rows",
					for kind in UnresolvedKind::ALL {
						div {
							key: "{kind:?}",
							class: "unresolved-row",
							"data-urgency": urgency_name(kind),
							"data-empty": summary.count(kind) == 0,
								span { class: "unresolved-count", "{summary.display_count(kind)}" }
							span { class: "unresolved-label",
								"{kind.label()}"
								small { "{kind.detail()}" }
							}
							if summary.count(kind) > 0 {
								button {
									class: "btn",
									r#type: "button",
									onclick: move |_| {
										if let Some(ResolveTasks(resolve)) = resolve {
											resolve.call(kind);
										}
									},
									"Resolve"
								}
							}
						}
					}
				}
			}
		}
	}
}

/// The name the stylesheet colors a kind of unresolved task by.
fn urgency_name(kind: UnresolvedKind) -> &'static str {
	match kind {
		UnresolvedKind::Unfinished => "unfinished",
		UnresolvedKind::Inbox => "inbox",
		UnresolvedKind::Unslotted => "unslotted",
	}
}
