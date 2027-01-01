//! The pieces every sheet is built from: sections, titles, the color chip and the
//! small icons.

use super::*;

/// Shared visual grouping for every editor. The sections every item has are
/// headed by the same icons as on the desktop.
#[component]
pub(crate) fn FormSection(title: &'static str, children: Element) -> Element {
	rsx! {
		section { class: "editor-section", aria_label: title,
			h3 { class: "editor-section-title",
				{section_icon(title)}
				"{title}"
			}
			{children}
		}
	}
}

/// The line icon beside a section's title, drawn in the title's color:
/// a calendar page, a details sheet, a folder, or two people.
fn section_icon(title: &str) -> Option<Element> {
	let shape = match title {
		"Occurrence" => rsx! {
			rect { x: "3", y: "4", width: "18", height: "17", rx: "2.5" }
			path { d: "M8 2v4M16 2v4M3 10h18" }
		},
		"Details" => rsx! {
			rect { x: "4", y: "3", width: "16", height: "18", rx: "2.5" }
			path { d: "M8 8.5h8M8 12.5h8M8 16.5h5" }
		},
		"Organization" => rsx! {
			path { d: "M4.5 4H8.6L10.6 6.5H19.5Q21.5 6.5 21.5 8.5V18Q21.5 20 19.5 20H4.5Q2.5 20 2.5 18V6Q2.5 4 4.5 4Z" }
		},
		"Meeting" => rsx! {
			circle { cx: "9", cy: "7.5", r: "3.5" }
			path { d: "M2.5 20V19Q2.5 15 6.5 15H11.5Q15.5 15 15.5 19V20" }
			path { d: "M15.5 4.2Q18.2 4.9 18.2 7.5Q18.2 10.1 15.5 10.8M18.5 15.2Q21.5 16 21.5 19V20" }
		},
		_ => return None,
	};
	Some(rsx! {
		svg {
			class: "section-icon",
			view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: "2",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			{shape}
		}
	})
}

pub(super) fn trash_icon() -> Element {
	rsx! {
		svg {
			class: "editor-footer-icon",
			view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: "2",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			path { d: "M4 6.5h16" }
			path { d: "M9 6.5V4.5Q9 3.5 10 3.5h4Q15 3.5 15 4.5V6.5" }
			path { d: "M6 6.5L7 19Q7.2 20.5 8.7 20.5h6.6Q16.8 20.5 17 19L18 6.5" }
			path { d: "M10 10.5v6M14 10.5v6" }
		}
	}
}

pub(super) fn chevron_up_icon() -> Element {
	rsx! {
		svg {
			class: "editor-footer-icon",
			view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: "2.5",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			path { d: "M4.5 15.5L12 8l7.5 7.5" }
		}
	}
}

pub(super) fn chevron_down_icon() -> Element {
	rsx! {
		svg {
			class: "editor-footer-icon",
			view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: "2.5",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			path { d: "M4.5 8.5L12 16l7.5-7.5" }
		}
	}
}

pub(super) fn open_external_icon() -> Element {
	rsx! {
		svg {
			view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: "2",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			path { d: "M18 13v5a1.5 1.5 0 0 1-1.5 1.5H6A1.5 1.5 0 0 1 4.5 18V7.5A1.5 1.5 0 0 1 6 6h5" }
			path { d: "M14.5 4.5h5v5" }
			path { d: "M10.5 13.5l9-9" }
		}
	}
}

/// The heading becomes a field only after a tap, as on the desktop.
#[component]
pub(crate) fn EditableTitle(
	value: String,
	busy: bool,
	readonly: bool,
	on_input: EventHandler<String>,
	on_commit: Option<EventHandler<()>>,
) -> Element {
	let mut editing = use_signal(|| false);
	let mut before_edit = use_signal(String::new);
	let finish = use_callback(move |()| {
		if !editing() {
			return;
		}
		editing.set(false);
		if let Some(commit) = on_commit {
			commit.call(());
		}
	});
	if readonly {
		return rsx! { "{value}" };
	}
	if editing() {
		rsx! {
			input {
				class: "client-input editor-title-input",
				r#type: "text",
				aria_label: "Title",
				disabled: busy,
				value,
				onmounted: move |event| async move {
					let _ = event.set_focus(true).await;
				},
				oninput: move |event| on_input.call(event.value()),
				onblur: move |_| finish.call(()),
				onkeydown: move |event| match event.key() {
					Key::Enter if !event.is_composing() => {
						event.prevent_default();
						finish.call(());
					}
					Key::Escape => {
						event.prevent_default();
						event.stop_propagation();
						editing.set(false);
						on_input.call(before_edit());
					}
					_ => {}
				},
			}
		}
	} else {
		rsx! {
			button {
				class: "editor-title-button",
				r#type: "button",
				aria_label: "Edit title: {value}",
				disabled: busy,
				onclick: move |_| {
					before_edit.set(value.clone());
					editing.set(true);
				},
				if value.is_empty() { "Add title" } else { "{value}" }
			}
		}
	}
}

/// The desktop's kind chip opens the item's color controls below the heading.
#[component]
pub(crate) fn ColorChip(
	source: day::Source,
	value: String,
	busy: bool,
	on_input: EventHandler<String>,
	on_pick: EventHandler<String>,
	conversion: Option<(ConversionKind, Result<Conversion, String>)>,
	on_convert: Option<EventHandler<Conversion>>,
) -> Element {
	let mut open = use_signal(|| false);
	let mut confirmation = use_signal(|| None::<Conversion>);
	let mut problem = use_signal(|| None::<String>);
	let menu_label = if conversion.is_some() {
		"Item options"
	} else {
		"Change color"
	};
	let chip_label = if conversion.is_some() {
		format!("Options for {}", source.name)
	} else {
		format!("Change color for {}", source.name)
	};
	let mut trigger = use_signal(|| None::<std::rc::Rc<MountedData>>);
	let dismiss = use_callback(move |()| {
		open.set(false);
		confirmation.set(None);
		problem.set(None);
		if let Some(button) = trigger.peek().clone() {
			spawn(async move {
				let _ = button.set_focus(true).await;
			});
		}
	});
	rsx! {
		div { class: "editor-color-control",
			onkeydown: move |event| {
				if open() && event.key() == Key::Escape {
					event.stop_propagation();
					event.prevent_default();
					dismiss.call(());
				}
			},
			button {
				class: "kind-chip color-chip",
				r#type: "button",
				disabled: busy,
				style: "background: {css_color(source.color)}; color: {css_color(on_color(source.color))};",
				aria_label: chip_label,
				aria_haspopup: "dialog",
				aria_expanded: open(),
				onmounted: move |event| trigger.set(Some(event.data())),
				onclick: move |_| {
					if open() {
						dismiss.call(());
					} else {
						open.set(true);
					}
				},
				"{source.name}"
			}
			if open() {
				Back { undo: dismiss }
				div { class: "color-menu-dismiss", onclick: move |_| dismiss.call(()) }
				div {
					class: "color-menu",
					role: "dialog",
					aria_label: menu_label,
					tabindex: "-1",
					onmounted: move |event| async move {
						let _ = event.set_focus(true).await;
					},
					if let Some(plan) = confirmation() {
						div { class: "color-conversion-confirm", tabindex: "-1",
							onmounted: move |event| async move { let _ = event.set_focus(true).await; },
							strong { "{plan.kind.action()}" }
							ul {
								for warning in &plan.warnings {
									li { "{warning}" }
								}
							}
							div { class: "color-conversion-actions",
								button { class: "btn", r#type: "button",
									aria_label: match plan.kind {
										ConversionKind::EventToTask => "Cancel event conversion",
										ConversionKind::TaskToTimeBlock => "Cancel task conversion",
									},
									onclick: move |_| confirmation.set(None),
									"Cancel"
								}
								button { class: "btn primary", r#type: "button", aria_label: "Confirm conversion", disabled: busy,
									onclick: move |_| {
										if let Some(on_convert) = on_convert {
											dismiss.call(());
											on_convert.call(plan.clone());
										}
									},
									"Convert"
								}
							}
						}
					} else {
						ColorField {
							value, busy, on_input,
							on_pick: move |value| {
								dismiss.call(());
								on_pick.call(value);
							},
						}
						if let Some((kind, plan)) = conversion {
							div { class: "color-conversion",
								button { class: "color-conversion-switch", r#type: "button", role: "switch", aria_checked: "false", aria_label: kind.action(), disabled: busy,
									onclick: move |_| {
										let reviewed = plan.clone().and_then(|mut conversion| {
											if conversion.kind == ConversionKind::TaskToTimeBlock {
												conversion.review_work_log(&day::load_config().task_work)?;
											}
											Ok(conversion)
										});
										match (reviewed, on_convert) {
											(Ok(plan), Some(on_convert)) if plan.warnings.is_empty() => {
												dismiss.call(());
												on_convert.call(plan);
											}
											(Ok(plan), Some(_)) => confirmation.set(Some(plan)),
											(Err(message), _) => problem.set(Some(message)),
											_ => {}
										}
									},
									span { class: "color-conversion-track", aria_hidden: "true" }
									"{kind.action()}"
								}
								if let Some(message) = problem() {
									p { class: "editor-error", role: "alert", "{message}" }
								}
							}
						}
					}
				}
			}
		}
	}
}
