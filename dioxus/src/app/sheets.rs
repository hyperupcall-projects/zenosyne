//! Sheet composition, separated from the calendar grid and persistent services.
use super::calendar_state::DayData;
use super::*;
use crate::back::Back;
use crate::focus;

#[component]
pub(super) fn NewItemSheet(
	day: NaiveDate,
	#[props(default)] range: Option<calendar_gestures::TimeRange>,
	capture: ai_input::Capture,
	#[props(default)] initial_kind: Option<create::Kind>,
	#[props(default)] initial_text: (String, String),
	#[props(default)] shared_picture: Option<std::path::PathBuf>,
	#[props(default)] start_capture: bool,
	on_close: EventHandler<()>,
) -> Element {
	let Session {
		mut config,
		mut revision,
	} = use_context::<Session>();
	let DayData {
		snapshot,
		calendar_sources,
		..
	} = use_context::<DayData>();
	let search = try_consume_context::<Selection>()
		.map(|selection| selection.search_state.read().clone())
		.unwrap_or_default();
	let current = config.read();
	let settings = current.calendar.clone();
	let calendars = calendar_sources();
	let default_calendar = calendar::default_calendar_id(&calendars, &settings);
	rsx! {
		create::CreateSheet {
			models: current.voice.clone(),
			settings,
			projects: current.projects.clone(),
			places: current.travel.clone(),
			calendars,
			default_calendar,
			day,
			range,
			capture,
			initial_kind,
			initial_text,
			shared_picture,
			start_capture,
			events: snapshot.read().as_ref().map(|snapshot| snapshot.events.clone()).unwrap_or_default(),
			time_format: current.appearance.time_format,
			appearance: current.appearance.clone(),
			search,
			on_config: move |saved| config.set(saved),
			on_created: move |()| revision.set(revision() + 1),
			on_close,
		}
	}
}

#[component]
pub(super) fn CalendarSheets() -> Element {
	let Session {
		mut config,
		mut revision,
		..
	} = use_context::<Session>();
	let navigation = use_context::<Navigation>();
	let Navigation {
		current_day,
		scrolled,
		follow_today,
		mut pending_open,
		..
	} = navigation;
	let Panels {
		mut agenda_filter,
		mut show_create,
		create_capture,
		mut create_kind,
		mut create_started,
		mut show_agenda,
		mut create_range,
		mut show_scratch,
		..
	} = use_context::<Panels>();
	let Selection {
		mut selected_block,
		mut focused_block,
		mut editing,
		block_writing,
		..
	} = use_context::<Selection>();
	let DayData {
		snapshot: snapshot_memo,
		display,
		..
	} = use_context::<DayData>();
	let day_nav = DayNav {
		current_day,
		selected_block,
		scrolled,
		follow_today,
		pending_open,
	};
	let settings = config.read().calendar.clone();
	let selected_day = current_day();
	let today = day::today(&settings);
	let snapshot = snapshot_memo();
	let model = display.read().0.clone();
	let edit_context = snapshot
		.as_ref()
		.map(|snapshot| EditContext::new(&config.read(), snapshot));
	let after_write = move |()| revision.set(revision() + 1);

	let modal = model
		.as_ref()
		.zip(edit_context.as_ref())
		.and_then(|(model, context)| {
			let id = selected_block()?;
			let event = snapshot
				.as_ref()?
				.events
				.iter()
				.find(|event| event.id == id)?;
			if event.is_habit() {
				return Some(rsx! {
					habits::RecordSheet {
						key: "{id}",
						event: event.clone(),
						today,
						time_format: config.read().appearance.time_format,
						revision,
						events: snapshot.as_ref()?.events.clone(),
						on_close: move |_| { let mut close = selected_block; close.set(None); },
						on_edit: move |event| editing.set(Some(event)),
					}
				});
			}
			let block = model.blocks.iter().find(|block| block.event.id == id)?;
			Some(time_block_modal(
				block,
				context,
				selected_block,
				focused_block,
				editing,
				block_writing,
				after_write,
			))
		});

	let focus_sheet = model
		.as_ref()
		.zip(edit_context.as_ref())
		.and_then(|(model, context)| {
			let id = focused_block()?;
			let block = model.blocks.iter().find(|block| block.event.id == id)?;
			let planned = id.clone();
			Some(rsx! {
				focus::FocusSheet {
					key: "{id}",
					block: block.clone(),
					context: context.clone(),
					config,
					on_close: move |()| focused_block.set(None),
					on_open: move |event| editing.set(Some(event)),
					on_saved: after_write,
					on_brain_dump: move |()| show_scratch.set(Some(scratch::Page::BrainDump)),
					on_plan: move |()| {
						focused_block.set(None);
						selected_block.set(Some(planned.clone()));
					},
				}
			})
		});

	let create_sheet = show_create().then(|| {
		rsx! {
			NewItemSheet {
				// A launcher shortcut for another kind replaces an open sheet.
				key: "{create_kind:?}",
				day: selected_day,
				range: create_range(),
				capture: create_capture(),
				initial_kind: create_kind(),
				start_capture: create_started(),
				on_close: move |()| {
					show_create.set(false);
					create_range.set(None);
					create_kind.set(None);
					create_started.set(false);
				},
			}
		}
	});

	let agenda_sheet = show_agenda().then(|| {
		rsx! {
			agenda::AgendaSheet {
				settings: settings.clone(),
				day: selected_day,
				today,
				revision,
				filter: agenda_filter(),
				on_day: move |day| {
					show_agenda.set(false);
					agenda_filter.set(None);
					navigation.select_page(Page::Do);
					day_nav.go_to(day, day == day::today(&config.peek().calendar));
				},
				on_open: move |event: Event| {
					let day = day::event_day(&event, &config.peek().calendar);
					show_agenda.set(false);
					agenda_filter.set(None);
					navigation.select_page(Page::Do);
					day_nav.go_to(day, day == day::today(&config.peek().calendar));
					pending_open.set(Some(PendingOpen::Linked(event.id)));
				},
				on_close: move |()| {
					show_agenda.set(false);
					agenda_filter.set(None);
				},
			}
		}
	});
	let edit_sheet = editing().zip(edit_context).map(|(event, context)| {
		rsx! {
			editor::Editor {
				key: "{event.id}",
				event,
				context,
				on_close: move |()| editing.set(None),
				on_saved: after_write,
				on_config: move |saved| config.set(saved),
			}
		}
	});

	rsx! { {modal} {focus_sheet} {create_sheet} {agenda_sheet} {edit_sheet} }
}
#[component]
pub(super) fn AuxiliarySheets() -> Element {
	let Session { config, .. } = use_context::<Session>();
	let Navigation {
		current_day,
		mut page,
		..
	} = use_context::<Navigation>();
	let Panels {
		mut show_scratch,
		mut show_more,
		mut show_me,
		mut show_clock,
		mut show_travel,
		mut show_log,
		mut show_about,
		note_opening,
		..
	} = use_context::<Panels>();
	let DayData {
		snapshot: snapshot_memo,
		..
	} = use_context::<DayData>();
	let selected_day = current_day();
	let snapshot = snapshot_memo();
	let notes_store = use_context::<notes::NotesStore>();
	let scratch_sheet = show_scratch().map(|page| {
		rsx! {
			scratch::ScratchSheet {
				config,
				page,
				on_close: move |()| show_scratch.set(None),
			}
		}
	});

	let more_sheet = show_more().then(|| {
		rsx! {
			more_menu::MoreSheet {
				left_out: config.read().mobile.left_out().collect::<Vec<_>>(),
				on_close: move |()| show_more.set(false),
				on_open: move |item| {
					show_more.set(false);
					match item {
						Item::Clock | Item::Alarms => show_clock.set(Some(timekeeping::View::Full)),
						Item::Tree => page.set(Page::Life),
						Item::Notepad => show_scratch.set(Some(scratch::Page::Notepad)),
						Item::Habits => page.set(Page::Habits),
						Item::Notes => page.set(Page::Notes),
						Item::Me => show_me.set(true),
						Item::People => page.set(Page::People),
						Item::Travel => show_travel.set(true),
						Item::BrainDump => show_scratch.set(Some(scratch::Page::BrainDump)),
						Item::ScreenTime => page.set(Page::ScreenTime),
						Item::Food => page.set(Page::Food),
						Item::Fitness => page.set(Page::Fitness),
						Item::Strength => page.set(Page::Strength),
						Item::Flow => page.set(Page::Flow),
						Item::Dashboards => page.set(Page::Dashboards),
						Item::Measurements => page.set(Page::Measurements),
						Item::Logs => show_log.set(true),
						Item::About => show_about.set(true),
						// The phone's More menu has no routines tile.
						Item::Routines => {}
					}
				},
			}
		}
	});

	let travel_sheet = show_travel().then(|| {
		let connections = travel::connections(selected_day, snapshot.as_ref(), &config.read());
		rsx! {
			travel::TravelSheet {
				config,
				day: selected_day,
				connections,
				on_close: move |()| show_travel.set(false),
			}
		}
	});

	let opened_note = note_opening().map(|id| {
		let mut note_opening = note_opening;
		rsx! {
			notes::OpenedNote {
				store: notes_store,
				id,
				on_close: move |()| note_opening.set(None),
			}
		}
	});

	rsx! {
		{scratch_sheet} {more_sheet} {travel_sheet} {opened_note}
		if show_me() { crate::me::MeSheet { config, on_close: move |()| show_me.set(false) } }
		app_drawer::AppDrawer {}
		if show_about() { about::AboutSheet { on_close: move |()| show_about.set(false) } }
		if show_clock() == Some(timekeeping::View::Full) {
			timekeeping::Sheet { on_close: move |()| show_clock.set(None) }
		}
		alarms::AlarmEditor { config }
	}
}
#[component]
pub(super) fn ViewSheet() -> Element {
	let Panels { view_sheet, .. } = use_context::<Panels>();
	rsx! { if view_sheet().is_some() { ViewForm {} } }
}

#[component]
pub(super) fn ViewForm() -> Element {
	let Session { mut config, .. } = use_context::<Session>();
	let Panels { mut view_sheet, .. } = use_context::<Panels>();
	let Selection {
		search_state,
		calendar_zoom,
		..
	} = use_context::<Selection>();
	let Auth { signed_in, .. } = use_context::<Auth>();
	let DayData {
		snapshot: snapshot_memo,
		calendar_sources,
		..
	} = use_context::<DayData>();
	let mut calendars_error = use_signal(|| None::<String>);
	let mut travel_color_open = use_signal(|| false);
	let snapshot = snapshot_memo();
	let settings = config.read().calendar.clone();
	let Some(view_tab) = view_sheet() else {
		return rsx! {};
	};
	let calendars = calendar_sources();
	let sections =
		day::source_sections(&calendar::display_sources(&calendars, &settings), &settings);
	let no_calendars = calendars.is_empty();
	let travel_shown = config.read().travel.show;
	let travel_color = zenosyne_core::hex::HexColor(settings.travel_color()).to_string();
	let has_travel_color = settings.travel_color.is_some();
	let mut save_travel_color = move |color| match day::set_travel_color(color) {
		Ok(saved) => {
			config.set(saved);
			calendars_error.set(None);
		}
		Err(error) => calendars_error.set(Some(error)),
	};
	let error = calendars_error().map(|message| {
		rsx! { p { class: "error-text", "{message}" } }
	});
	let sections = sections
		.into_iter()
		.filter(|(_, rows)| !rows.is_empty())
		.map(|(heading, rows)| {
			let rows = rows.into_iter().map(|row| {
				// A Google calendar's swatch and name open its colors and its
				// dialog; a task list or one of the app's kinds is a switch.
				if heading == "Google Calendars"
					&& let Some(source) = calendars.iter().find(|source| source.id == row.id)
				{
					return rsx! {
						google_calendars::Row {
							key: "{row.id}",
							source: source.clone(),
							shown: row.color,
							enabled: row.enabled,
							calendars: calendars.clone(),
							error: calendars_error,
						}
					};
				}
				let swatch = format!("background:{};", css_color(row.color));
				let enabled = row.enabled;
				let id = row.id.clone();
				rsx! {
					button {
						key: "{row.id}",
						class: "source-row",
						role: "switch",
						aria_checked: enabled.to_string(),
						onclick: move |_| {
							let calendars = calendar_sources();
							match day::set_source_enabled(&calendars, &id, !enabled) {
								Ok(saved) => {
									config.set(saved);
									calendars_error.set(None);
								}
								Err(error) => calendars_error.set(Some(error)),
							}
						},
						span { class: "source-swatch", style: "{swatch}" }
						span { class: "source-name", "{row.name}" }
						span { class: "source-switch", span { class: "source-knob" } }
					}
				}
			});
			let travel_row = (heading == "Zenosyne").then(|| {
				rsx! {
					div { class: "travel-source-row",
						div { class: "color-popover-anchor",
							button {
								class: "source-swatch", r#type: "button",
								aria_label: "Color for Travel", aria_expanded: travel_color_open(),
								style: "background:{travel_color};",
								onclick: move |_| { let open = travel_color_open(); travel_color_open.set(!open); }
							}
							if travel_color_open() {
								timetables::ColorPopover { on_close: move |()| travel_color_open.set(false),
									label { class: "item-color-custom",
										"Travel color"
										input { r#type: "color", value: "{travel_color}",
											onchange: move |event| {
												if let Ok(color) = zenosyne_core::hex::parse(&event.value()) {
													save_travel_color(Some(zenosyne_core::hex::HexColor(color)));
												}
											}
										}
									}
									button { class: "btn editor-wide", r#type: "button", disabled: !has_travel_color,
										onclick: move |_| save_travel_color(None), "Reset to default"
									}
								}
							}
						}
						button {
							class: "source-row",
							role: "switch",
							aria_checked: travel_shown.to_string(),
							onclick: move |_| match day::set_travel_shown(!travel_shown) {
								Ok(saved) => {
									config.set(saved);
									calendars_error.set(None);
								}
								Err(error) => calendars_error.set(Some(error)),
							},
							span { class: "source-name", "Travel" }
							span { class: "source-switch", span { class: "source-knob" } }
						}
					}
				}
			});
			rsx! {
				section { key: "{heading}", class: "source-section",
					h3 { class: "source-heading", "{heading}" }
					{rows}
					{travel_row}
				}
			}
		});
	let (labels, locations) = day::search_choices(
		snapshot
			.as_ref()
			.map(|snapshot| snapshot.events.as_slice())
			.unwrap_or_default(),
		&search_state.read(),
	);
	let view_tab_button = |label: &'static str, this: ViewTab| {
		rsx! {
			button {
				class: "nav-tab",
				aria_pressed: (view_tab == this).to_string(),
				onclick: move |_| view_sheet.set(Some(this)),
				"{label}"
			}
		}
	};
	// The desktop's View sheet: which calendars show, and a filter that
	// narrows every view.
	rsx! {
		div {
			class: "modal-backdrop",
			onclick: move |_| view_sheet.set(None),
			Back { undo: move |()| view_sheet.set(None) }
			div {
				class: "modal",
				role: "dialog",
				aria_label: "View",
				onclick: move |event| event.stop_propagation(),
				div { class: "modal-head",
					h2 { class: "modal-title", {crate::page_title::picture(zenosyne_core::quick_menu::Page::Timeline)} "View" }
					div { class: "spacer" }
					button {
						class: "modal-close",
						title: "Close",
						onclick: move |_| view_sheet.set(None),
						"×"
					}
				}
				div { class: "sheet-tabs",
					{view_tab_button("Calendars", ViewTab::Calendars)}
					{view_tab_button("Filter", ViewTab::Filter)}
					{view_tab_button("Other", ViewTab::Other)}
				}
				div { class: "modal-body",
					if view_tab == ViewTab::Filter {
						search::SearchFields {
							search: search_state,
							labels,
							locations,
							projects: config.read().projects.clone(),
						}
					} else if view_tab == ViewTab::Other {
						HiddenEvents {}
						calendar_gestures::ZoomControls { zoom: calendar_zoom }
					} else {
						{error}
						{sections}
						timetables::Section { calendars: calendars.clone() }
						if no_calendars {
							p { class: "empty-note",
								if signed_in() {
									"No calendars yet. Use Actions → Sync now to load them."
								} else {
									"Connect Google to load your calendars."
								}
							}
						}
					}
				}
			}
		}
	}
}

#[component]
fn HiddenEvents() -> Element {
	let Session {
		config, revision, ..
	} = use_context::<Session>();
	let Navigation {
		current_day,
		page,
		plan_view,
		plan_days,
		plan_anchor,
		..
	} = use_context::<Navigation>();
	let Selection { search_state, .. } = use_context::<Selection>();
	let crate::calendar_data::Changes(mut changes) = use_context();
	let habits::EventNames(names) = use_context();
	let mut error = use_signal(|| None::<String>);
	let config = config.read();
	let settings = &config.calendar;
	let planning = page() == Page::Plan;
	let dates = if planning {
		crate::schedule::schedule_dates(
			plan_view(),
			plan_anchor(),
			plan_days(),
			settings.first_day_of_week,
		)
	} else {
		vec![current_day()]
	};
	let hour = if planning && plan_view() == PlanView::Schedule {
		0
	} else {
		settings.day_start_hour()
	};
	let (loaded, _) =
		crate::calendar_data::use_calendar(dates.clone(), settings.clone(), revision, false);
	let loaded = loaded.read();
	let snapshot = loaded
		.as_ref()
		.and_then(|result| result.as_ref().ok())
		.filter(|(loaded_dates, _)| *loaded_dates == dates)
		.map(|(_, snapshot)| snapshot);
	let hidden = snapshot.map(|snapshot| calendar::hidden::in_view(&snapshot.events, &dates, hour));
	let time_format = config.appearance.time_format;
	rsx! {
		section { class: "source-section",
			h3 { class: "source-heading", "Hidden" }
			if let Some(message) = error() {
				p { class: "error-text", "{message}" }
			}
			if let Some(hidden) = hidden {
				if hidden.is_empty() {
					p { class: "empty-note", "No hidden events in this view." }
				}
				for entry in hidden {
					{
						let mut entry = entry.clone();
						names.read().name_event(&mut entry);
						let title = day::display_title(&entry, &search_state.read());
						let calendar_id = entry.calendar_id.clone();
						let event_id = entry.id.clone();
						rsx! {
							div { key: "{entry.calendar_id}/{entry.id}", class: "editor-reminder-default",
								div { class: "source-name",
									strong { "{title}" }
									p { class: "hint", "{entry.start.format(\"%a, %b %-d\")}",
										if !entry.all_day { " · {calendar::time_format::clock(entry.start, time_format)}" }
									}
								}
								button { class: "btn small",
									onclick: move |_| {
										let (calendar_id, event_id) = (calendar_id.clone(), event_id.clone());
										spawn(async move {
											match editor::worker(move || calendar::hidden::set(&calendar_id, &event_id, false)).await {
												Ok(()) => { changes += 1; error.set(None); }
												Err(message) => error.set(Some(format!("Could not unhide the event: {message}"))),
											}
										});
									},
									"Unhide"
								}
							}
						}
					}
				}
			} else if let Some(Err(message)) = loaded.as_ref() {
				p { class: "error-text", "Could not load hidden events: {message}" }
			}
		}
	}
}
/// The log, beneath whatever warnings and errors are waiting in `children`,
/// in a card over the page. Tapping anywhere else puts it away.
#[component]
pub(super) fn LogSheet(#[props(default)] children: Element) -> Element {
	let SyncState {
		google_log,
		database_sync_log,
		..
	} = use_context::<SyncState>();
	let Panels { mut show_log, .. } = use_context::<Panels>();
	let log_entries = move || merged_log(database_sync_log(), google_log());
	rsx! {
		if show_log() {
			div { class: "modal-backdrop", onclick: move |_| show_log.set(false),
				Back { undo: move |()| show_log.set(false) }
				div { class: "modal", role: "dialog", aria_label: "Logs", onclick: move |event| event.stop_propagation(),
					div { class: "modal-head",
						h2 { class: "modal-title", {crate::page_title::picture(zenosyne_core::quick_menu::Page::Logs)} "Logs" }
						button { class: "modal-close", r#type: "button", title: "Close", onclick: move |_| show_log.set(false), "×" }
					}
					div { class: "modal-body log-body",
						{children}
						if log_entries().is_empty() {
							p { class: "log-entry hint", "Nothing has been logged yet." }
						}
						for (time, text, failed, key) in log_entries() {
							p { key: "{key}", class: if failed { "log-entry failed" } else { "log-entry" },
								button {
									class: "log-time hint",
									r#type: "button",
									aria_label: "Copy log entry",
									onclick: {
										let text = text.clone();
										move |_| {
											let _ = crate::media_input::copy("Log entry", &text);
										}
									},
									"{time}"
								}
								span { class: "log-text", "{text}" }
							}
						}
					}
				}
			}
		}
	}
}
