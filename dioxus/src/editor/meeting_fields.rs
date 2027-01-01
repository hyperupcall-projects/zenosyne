//! An event's meeting: its link and guests, and answering an invitation.

use super::*;

/// Full Meeting section for the mobile editor: Organizer (with ownership transfer),
/// join/reply actions, Video call, and two-column Guests + Guest permissions.
#[component]
pub(crate) fn MeetingEditor(
	form: meeting::Form,
	event: Option<Event>,
	block: bool,
	context: EditContext,
	busy: bool,
	on_saved: EventHandler<()>,
	on_action: EventHandler<meeting::Action>,
) -> Element {
	let people_store = try_use_context::<Signal<crate::people::Store>>();
	let displayed = form.displayed_organizer();
	let organizer_name = if !displayed.is_empty() {
		displayed
	} else if let Some(primary) = context
		.calendars
		.iter()
		.find(|c| c.primary && !c.is_task_list())
		.filter(|_| {
			event.is_none()
				|| event
					.as_ref()
					.is_some_and(|e| e.details.attendance.organizer)
		}) {
		primary.id.clone()
	} else {
		"Unknown".to_owned()
	};

	let search_contacts = |query: &str, taken: &[String]| -> Vec<zenosyne_core::people::Invitee> {
		if let Some(store) = people_store {
			store.read().search_people(&context.events, query, taken)
		} else {
			zenosyne_core::people::search_invitees(
				&[],
				calendar::event_people(&context.events),
				query,
				taken,
			)
		}
	};

	// Organizer suggestions when changing organizer.
	let org_taken = if form.organizer_email.is_empty() {
		Vec::new()
	} else {
		vec![form.organizer_email.clone()]
	};
	let org_found = if !block && form.can_change_organizer && form.changing_organizer {
		search_contacts(&form.organizer_query, &org_taken)
	} else {
		Vec::new()
	};
	let org_typed = form.organizer_query.trim().to_owned();
	let org_custom_email = meeting::is_email(&org_typed)
		&& !org_found
			.iter()
			.any(|p| p.email.eq_ignore_ascii_case(&org_typed));

	// Guest suggestions when searching for guests.
	let guest_taken: Vec<String> = form.guests.iter().map(|g| g.email.clone()).collect();
	let guest_typed = form.query.trim().to_owned();
	let guest_found = if !block && form.can_invite && !guest_typed.is_empty() {
		search_contacts(&form.query, &guest_taken)
	} else {
		Vec::new()
	};
	let guest_custom_email = meeting::is_email(&guest_typed)
		&& !guest_found
			.iter()
			.any(|p| p.email.eq_ignore_ascii_case(&guest_typed))
		&& !guest_taken
			.iter()
			.any(|t| t.eq_ignore_ascii_case(&guest_typed));
	let own_email = event
		.as_ref()
		.and_then(|e| e.details.attendance.own_email.clone());
	let fallback_attendees = event
		.as_ref()
		.map(|e| e.details.attendees.clone())
		.unwrap_or_default();
	let org_submit = if meeting::is_email(&org_typed) {
		meeting::Action::OrganizerSubmitTyped
	} else if let Some(first) = org_found.first() {
		meeting::Action::OrganizerSelect {
			email: first.email.clone(),
			name: first.name.clone(),
		}
	} else {
		meeting::Action::OrganizerSubmitTyped
	};
	let guest_submit = if meeting::is_email(&guest_typed) {
		meeting::Action::AddTyped
	} else if let Some(first) = guest_found.first() {
		meeting::Action::Add {
			email: first.email.clone(),
			name: first.name.clone(),
		}
	} else {
		meeting::Action::AddTyped
	};
	let guest_query_val = form.query.clone();
	let org_query_val = form.organizer_query.clone();
	let settings_for_org = context.settings.clone();
	let settings_for_org_q = context.settings.clone();
	let settings_for_guest_q = context.settings.clone();

	let guests_view = rsx! {
		Field { label: "Guests",
			if form.guests.is_empty() {
				if !fallback_attendees.is_empty() {
					for guest in fallback_attendees {
						p { key: "{guest}", class: "editor-value", "{guest}" }
					}
				} else if !form.can_invite {
					p { class: "empty-note", "No guests" }
				}
			}
			for guest in form.guests.iter().cloned() {
				{
					let mine = own_email
						.as_deref()
						.is_some_and(|own| own.eq_ignore_ascii_case(&guest.email));
					let email_opt = guest.email.clone();
					let email_rm = guest.email.clone();
					let mut sub = Vec::new();
					if !guest.name.is_empty() {
						sub.push(guest.email.as_str());
					}
					if guest.optional {
						sub.push("optional");
					}
					sub.push(guest.response.label());
					let sub_text = sub.join(" · ");
					let label = guest.label().to_owned();
					rsx! {
						div { key: "{guest.email}", class: "editor-item",
							span { class: "editor-item-name",
								"{label}"
								span { class: "hint editor-item-sub", "{sub_text}" }
							}
							if form.can_manage && !mine {
								label { class: "editor-check",
									input {
										r#type: "checkbox",
										checked: guest.optional,
										disabled: busy,
										onchange: move |e: FormEvent| {
											on_action.call(meeting::Action::Optional(email_opt.clone(), e.checked()));
										},
									}
									span { "Optional" }
								}
								button {
									class: "modal-close",
									r#type: "button",
									aria_label: "Remove {label}",
									disabled: busy,
									onclick: move |_| on_action.call(meeting::Action::Remove(email_rm.clone())),
									"×"
								}
							}
						}
					}
				}
			}
			if !block && form.can_invite {
				form {
					onsubmit: move |e| {
						e.prevent_default();
						// It may sit inside another form, such as the add sheet's.
						e.stop_propagation();
						on_action.call(guest_submit.clone());
					},
					input {
						class: "client-input",
						r#type: "text",
						placeholder: "Add guests",
						disabled: busy,
						value: "{guest_query_val}",
						oninput: move |e| {
							let q = e.value();
							if let Some(store) = people_store {
								crate::people::search_guests(store, settings_for_guest_q.clone(), q.clone());
							}
							on_action.call(meeting::Action::Query(q));
						},
					}
				}
				if let Some(problem) = &form.problem {
					p { class: "editor-error", "{problem}" }
				}
				if guest_custom_email {
					button {
						class: "btn editor-wide editor-choice",
						r#type: "button",
						disabled: busy,
						onclick: move |_| on_action.call(meeting::Action::AddTyped),
						"Add {guest_typed}"
					}
				}
				if !guest_found.is_empty() {
					div { class: "editor-people-list",
						for person in guest_found {
							{
								let email = person.email.clone();
								let name = person.name.clone();
								let label = if name.is_empty() {
									email.clone()
								} else {
									format!("{name} · {email}")
								};
								rsx! {
									button {
										key: "{email}",
										class: "editor-item editor-pick",
										r#type: "button",
										disabled: busy,
										onclick: move |_| {
											on_action.call(meeting::Action::Add {
												email: email.clone(),
												name: name.clone(),
											});
										},
										span { class: "editor-item-name", "{label}" }
									}
								}
							}
						}
					}
				}
			}
		}
	};

	let locked = form.permissions.modify;
	let permissions_view = rsx! {
		Field { label: "Guest permissions",
			button {
				class: "source-row",
				r#type: "button",
				role: "switch",
				aria_checked: form.permissions.modify.to_string(),
				disabled: busy,
				onclick: move |_| on_action.call(meeting::Action::Modify(!form.permissions.modify)),
				span { class: "source-switch", aria_hidden: "true", span { class: "source-knob" } }
				span { class: "source-name", "Modify event" }
			}
			button {
				class: "source-row",
				r#type: "button",
				role: "switch",
				aria_checked: form.permissions.invite_others.to_string(),
				disabled: busy || locked,
				onclick: move |_| on_action.call(meeting::Action::InviteOthers(!form.permissions.invite_others)),
				span { class: "source-switch", aria_hidden: "true", span { class: "source-knob" } }
				span { class: "source-name", "Invite others" }
			}
			button {
				class: "source-row",
				r#type: "button",
				role: "switch",
				aria_checked: form.permissions.see_guests.to_string(),
				disabled: busy || locked,
				onclick: move |_| on_action.call(meeting::Action::SeeGuests(!form.permissions.see_guests)),
				span { class: "source-switch", aria_hidden: "true", span { class: "source-knob" } }
				span { class: "source-name", "See guest-list" }
			}
		}
	};

	let mut video_choices = vec![
		meeting::Conference::None,
		meeting::Conference::Meet,
		meeting::Conference::Zoom,
	];
	if form.conference == meeting::Conference::Other {
		video_choices.push(meeting::Conference::Other);
	}
	let primary_email = context
		.calendars
		.iter()
		.find(|c| c.primary && !c.is_task_list())
		.map(|c| c.id.clone());
	let zoom_url = event
		.as_ref()
		.filter(|e| form.zoom_unfinished(&e.details))
		.and_then(|e| meeting::zoom_setup_url(&e.details.link, primary_email.as_deref()));

	rsx! {
		// 1. Organizer at top of Meeting section, regular label font size.
		Field { label: "Organizer",
			div { class: "editor-row",
				p { class: "editor-value editor-grow", "{organizer_name}" }
				if !block && form.can_change_organizer {
					if form.new_organizer.is_some() {
						button {
							class: "btn small",
							r#type: "button",
							disabled: busy,
							onclick: move |_| on_action.call(meeting::Action::OrganizerReset),
							"Reset"
						}
					}
					button {
						class: "btn small",
						r#type: "button",
						disabled: busy,
						onclick: move |_| {
							if !form.changing_organizer
								&& let Some(store) = people_store
							{
								crate::people::ensure_loaded(store, settings_for_org.clone());
							}
							on_action.call(meeting::Action::OrganizerToggle);
						},
						if form.changing_organizer { "Cancel" } else { "Change" }
					}
				}
			}
			if form.new_organizer.is_some() {
				p { class: "hint", "Ownership transfers when you save." }
			}
			if !block && form.can_change_organizer && form.changing_organizer {
				form {
					onsubmit: move |e| {
						e.prevent_default();
						e.stop_propagation();
						on_action.call(org_submit.clone());
					},
					input {
						class: "client-input",
						r#type: "text",
						placeholder: "Search contacts or enter email…",
						disabled: busy,
						value: "{org_query_val}",
						oninput: move |e| {
							let q = e.value();
							if let Some(store) = people_store {
								crate::people::search_guests(store, settings_for_org_q.clone(), q.clone());
							}
							on_action.call(meeting::Action::OrganizerQuery(q));
						},
					}
				}
				if let Some(problem) = &form.organizer_problem {
					p { class: "editor-error", "{problem}" }
				}
				if org_custom_email {
					button {
						class: "btn editor-wide editor-choice",
						r#type: "button",
						disabled: busy,
						onclick: move |_| on_action.call(meeting::Action::OrganizerSubmitTyped),
						"Set organizer: {org_typed}"
					}
				}
				if !org_found.is_empty() {
					div { class: "editor-people-list",
						for person in org_found {
							{
								let email = person.email.clone();
								let name = person.name.clone();
								let label = if name.is_empty() {
									email.clone()
								} else {
									format!("{name} · {email}")
								};
								rsx! {
									button {
										key: "{email}",
										class: "editor-item editor-pick",
										r#type: "button",
										disabled: busy,
										onclick: move |_| {
											on_action.call(meeting::Action::OrganizerSelect {
												email: email.clone(),
												name: name.clone(),
											});
										},
										span { class: "editor-item-name", "{label}" }
									}
								}
							}
						}
					}
				}
			}
		}
		if let Some(ev) = event {
			MeetingActions {
				event: ev,
				settings: context.settings.clone(),
				reply_to_series: form.reply_to_series,
				on_saved,
				on_action,
			}
		}
		// 2. Video call underneath Organizer.
		if !block && form.can_manage {
			Field { label: "Video call",
				select {
					class: "client-input",
					aria_label: "Video call",
					disabled: busy,
					onchange: move |e| {
						let choice = match e.value().as_str() {
							"Google Meet" => meeting::Conference::Meet,
							"Zoom" => meeting::Conference::Zoom,
							"Other video call" => meeting::Conference::Other,
							_ => meeting::Conference::None,
						};
						on_action.call(meeting::Action::Conference(choice));
					},
					for choice in video_choices {
						option {
							key: "{choice}",
							value: "{choice}",
							selected: form.conference == choice,
							"{choice}"
						}
					}
				}
				if form.zoom_wanted() {
					p { class: "hint",
						"Saving opens this event on Google Calendar, to choose Add Zoom Meeting. Guests are emailed when you save it there."
					}
				}
				if let Some(url) = zoom_url {
					button {
						class: "btn editor-wide",
						r#type: "button",
						onclick: move |_| {
							let url = url.clone();
							spawn(async move {
								let _ = worker(move || calendar::oauth::open_in_browser(&url)).await;
							});
						},
						"Add Zoom on Google Calendar"
					}
				}
			}
		}
		// 3. Guests (left half) and Guest permissions (right half).
		if !block && form.can_manage {
			div { class: "editor-meeting-guests",
				{guests_view}
				{permissions_view}
			}
			if !form.guests.is_empty() || form.new_organizer.is_some() {
				label { class: "editor-check",
					input {
						r#type: "checkbox",
						checked: form.notify,
						disabled: busy,
						onchange: move |e: FormEvent| on_action.call(meeting::Action::Notify(e.checked())),
					}
					span { "Email invitations and updates to guests" }
				}
			}
		} else {
			{guests_view}
		}
	}
}

/// Joining a call, and answering an invitation.
#[component]
pub(crate) fn MeetingActions(
	event: Event,
	settings: CalendarSettings,
	/// Whether an occurrence is answered for its whole series, as on the
	/// desktop.
	reply_to_series: bool,
	on_saved: EventHandler<()>,
	on_action: EventHandler<meeting::Action>,
) -> Element {
	let attendance = event.details.attendance.clone();
	let mut answer = use_signal(move || attendance.own_response());
	let mut busy = use_signal(|| false);
	// Answers on their way to Google, which the timeline draws locked too.
	let replies = try_use_context::<crate::calendar_data::Replies>();
	let sending = replies.and_then(|crate::calendar_data::Replies(replies)| {
		replies
			.read()
			.iter()
			.find(|reply| reply.covers(&event))
			.map(|reply| reply.response)
	});
	// The answer on its way is the one picked out; the event's own answer only
	// changes once Google takes it.
	let shown = sending.or(answer());
	let mut error = use_signal(|| None::<String>);
	let join = meeting::join_link(&event.details);
	let email = event
		.details
		.attendance
		.can_reply()
		.then(|| event.details.attendance.own_email.clone())
		.flatten();
	if join.is_none() && email.is_none() {
		return rsx! {};
	}
	// The answers Google takes, in the desktop's order.
	let choices = [
		(meeting::Response::Accepted, "Yes"),
		(meeting::Response::Declined, "No"),
		(meeting::Response::Tentative, "Maybe"),
	];
	let occurrence = event.details.recurring_event_id.is_some();
	// An occurrence answered for its series, and a repeating invitation from
	// the Inbox, which is its series, answer every occurrence.
	let to_series = occurrence && reply_to_series;
	let series = if to_series {
		event.details.recurring_event_id.clone()
	} else {
		(!event.details.recurrence.is_empty()).then(|| event.id.clone())
	};
	rsx! {
		if let Some(url) = join {
			button {
				class: "btn primary editor-wide",
				onclick: move |_| {
					let url = url.clone();
					spawn(async move {
						if let Err(message) = worker(move || calendar::oauth::open_in_browser(&url)).await {
							error.set(Some(message));
						}
					});
				},
				"Join meeting"
			}
		}
		if let Some(email) = email {
			Field { label: "Going?",
				div { class: "editor-row", "data-sending": sending.is_some(),
					for (response, label) in choices {
						{
							let email = email.clone();
							let event = event.clone();
							let series = series.clone();
							let chosen = shown == Some(response);
							rsx! {
								button {
									key: "{label}",
									class: if chosen { "btn primary editor-grow" } else { "btn editor-grow" },
									aria_pressed: chosen.to_string(),
									disabled: busy() || sending.is_some(),
									onclick: move |_| {
										if chosen || sending.is_some() {
											return;
										}
										// The event keeps its answer and look, locked, until
										// Google takes the new one. A repeating invitation from
										// the Inbox is its series, so it answers every
										// occurrence.
										let reply = calendar::meeting::PendingReply {
											id: event.id.clone(),
											series: series.clone(),
											response,
											was_waiting: event.details.attendance.awaits_reply(),
										};
										if let Some(crate::calendar_data::Replies(mut replies)) = replies {
											replies.write().push(reply);
										}
										busy.set(true);
										error.set(None);
										let email = email.clone();
										let event = event.clone();
										spawn(async move {
											let id = event.id.clone();
											let result = worker(move || {
												calendar::reply_to_event(
													&event.calendar_id,
													&event.id,
													to_series,
													&email,
													response,
												)
											})
											.await;
											busy.set(false);
											match result {
												Ok(()) => {
													answer.set(Some(response));
													// Google's copy, of the whole series when it was
													// answered, is stored by now: read it back.
													on_saved.call(());
													if let Some(crate::calendar_data::Changes(mut changes)) =
														try_consume_context::<crate::calendar_data::Changes>()
													{
														changes.set(changes() + 1);
													}
												}
												Err(message) => error.set(Some(message)),
											}
											if let Some(crate::calendar_data::Replies(mut replies)) = replies {
												replies.write().retain(|reply| reply.id != id);
											}
										});
									},
									"{label}"
								}
							}
						}
					}
				}
			}
		}
		if occurrence {
			label { class: "editor-check",
				input {
					r#type: "checkbox",
					checked: reply_to_series,
					disabled: busy() || sending.is_some(),
					onchange: move |e: FormEvent| on_action.call(meeting::Action::ReplyToSeries(e.checked())),
				}
				span { "Answer for all events in the series" }
			}
		}
		if sending.is_some() {
			p { class: "hint", style: "font-style: italic;", "Sending your answer to Google…" }
		}
		if let Some(message) = error() {
			p { class: "editor-error", role: "alert", "{message}" }
		}
	}
}
