//! Windows, timers, the config file and other things the app reacts to.

use super::*;

pub(super) fn update(state: &mut State, message: SystemMessage) -> Task<Message> {
	match message {
		SystemMessage::TaskPopoverBounds(_) | SystemMessage::ClockPopoverBounds(_) => Task::none(),
		SystemMessage::SystemThemeMode(mode) => {
			state.system_theme = mode;
			Task::none()
		}
		SystemMessage::EditorWindowOpened(id) => {
			if state.editor_window == Some(id) {
				if state.weekly() && state.range_view_active() {
					ui::calendar::scroll_week_to_now(
						state.calendar.hour_height,
						state.config.calendar.day_end_minutes(),
					)
				} else if state.day_plan_active() {
					ui::calendar::scroll_to_now(
						state.calendar.hour_height,
						state.config.calendar.day_end_minutes(),
					)
				} else {
					Task::none()
				}
			} else {
				window::close(id)
			}
		}
		SystemMessage::FlashFrame(now) => {
			state.now = now;

			match &state.flash {
				Some(flash) if flash.alpha(now).is_none() => {
					Task::done(Message::System(SystemMessage::FlashFinished))
				}
				_ => Task::none(),
			}
		}
		SystemMessage::Dismiss => dismiss(state),
		SystemMessage::SoundRendered(Ok(pcm), spec) => {
			state.audio_error = None;
			state.audio.set_gain(spec.gain);
			state.audio.play(audio::Play {
				pcm,
				repeats: spec.repeats,
				fade_in: spec.fade_in,
			});

			Task::none()
		}
		SystemMessage::SoundRendered(Err(error), _) => {
			log::warn!("could not prepare the alarm sound: {error}");
			state.audio_error = Some(error);
			Task::none()
		}
		SystemMessage::NotificationPosted(Err(error)) => {
			log::warn!("could not post the notification: {error}");
			Task::none()
		}
		SystemMessage::NotificationPosted(Ok(())) => Task::none(),
		SystemMessage::ConfigSaved(result) => {
			if let Err(error) = &result {
				log::warn!("could not save the config: {error}");
			}
			state.config_error = result.err();

			Task::none()
		}
		SystemMessage::DatabaseSyncPolled => crate::local_poll::start(state),
		SystemMessage::DatabasePolled(polled) => crate::local_poll::apply(state, polled),
		SystemMessage::ActivityTick => {
			state.activity.tick(Instant::now());
			Task::none()
		}
		SystemMessage::ConfigReloaded(mut config) => {
			let mut tokens_changed = false;
			if config.openrouter != state.disk_config.openrouter {
				state.inbox.voice.refresh_token();
				tokens_changed = true;
			}
			if config.travel.api_key != state.disk_config.travel.api_key {
				state.travel.mapbox.0.refresh();
				tokens_changed = true;
			}
			// A token synced from another device is checked once Settings
			// shows it.
			let check = if tokens_changed && state.screen == Screen::Settings {
				super::on_settings::check_tokens(state)
			} else {
				Task::none()
			};
			// This process's own save, coming back.
			if config.stored_same(&state.disk_config) {
				return check;
			}
			let disk_before = std::mem::replace(&mut state.disk_config, config.clone());
			// A model can sync while the provider selection is waiting to save.
			let provider = state.config.voice.voice_provider;
			let provider_pending = state.save_queued
				&& provider != disk_before.voice.voice_provider
				&& config.voice.voice_provider == disk_before.voice.voice_provider;
			if provider_pending {
				config.voice.voice_provider = provider;
			}
			if config.stored_same(&state.config) {
				return check;
			}
			let previous = std::mem::replace(&mut state.config, config);
			crate::travel::adopt_routes(state, &disk_before.travel.routes);
			if previous.notes != state.config.notes {
				if let Err(error) = state.notes.configure(state.config.notes.path()) {
					state.notes.error = Some(error);
				}
				state.notes.directory_input = state.config.notes.directory.clone();
			}
			if previous.views != state.config.views {
				state.view_layout_input = None;
				state.border_color_input = None;
			}
			state.save_queued = provider_pending;
			// The phone can flip this switch too, through the synced config.
			state.travel.show = state.config.travel.show;
			if previous.notepad.text != state.config.notepad.text {
				state.notepad = editor::Content::with_text(&state.config.notepad.text);
			}
			// Keep an open brain dump in step with an edit made outside the
			// app, without disturbing a page that is not open.
			if previous.brain_dump != state.config.brain_dump
				&& let Some(date) = state.brain_dump.open
			{
				let text = state
					.config
					.brain_dump
					.get(date)
					.unwrap_or_default()
					.to_owned();
				state.brain_dump.editor = iced::widget::text_editor::Content::with_text(&text);
			}
			state.audio.set_gain(state.config.alarm.sound.gain());
			state.calendar.apply_task_colors(&state.config.calendar);
			if previous.calendar.day_start_hour() != state.config.calendar.day_start_hour() {
				let day =
					calendar::day_at(crate::clock::now(), state.config.calendar.day_start_hour());
				state
					.calendar
					.set_day_end_hour(state.config.calendar.day_start_hour());
				state.calendar.set_day(day, day);
			}
			let mut tasks = vec![check];
			if state.screen == Screen::Life {
				let page = state.life.page;
				tasks.push(crate::life::update(
					state,
					crate::life::Action::ShowPage(page),
				));
			}
			let pane_widths_changed =
				previous.views.calendar_width != state.config.views.calendar_width;
			let views_changed = pane_widths_changed
				|| (state.sidebar.is_some() && previous.views.margin != state.config.views.margin);
			if views_changed {
				if state.sidebar.is_none() {
					state.main_size.height = state.config.window.height;
				}
				tasks.push(apply_view_sizes(state));
			}
			if state.sidebar.is_none()
				&& let Some(id) = state.main_window
			{
				if previous.window.always_on_top != state.config.window.always_on_top {
					tasks.push(window::set_level(
						id,
						level(state.config.window.always_on_top),
					));
				}
				if !views_changed
					&& (previous.window.width != state.config.window.width
						|| previous.window.height != state.config.window.height)
				{
					state.main_size.height = state.config.window.height;
					tasks.push(apply_view_sizes(state));
				}
			}
			if previous.calendar != state.config.calendar {
				tasks.push(show_calendar(state));
				if previous.calendar.sleep_schedule != state.config.calendar.sleep_schedule
					|| previous.calendar.sleep_schedule_changes
						!= state.config.calendar.sleep_schedule_changes
				{
					tasks.push(refresh_week_after_write(state));
				}
			}
			log::info!("reloaded config from disk");
			Task::batch(tasks)
		}
		SystemMessage::SaveRequested => {
			if !state.save_queued {
				return Task::none();
			}
			state.save_queued = false;
			let baseline = std::mem::replace(&mut state.disk_config, state.config.clone());
			let config = state.config.clone();
			let recolored = state.calendar.is_signed_in()
				&& calendar::sources::ZenosyneSource::ALL
					.into_iter()
					.any(|kind| kind.color(&baseline.calendar) != kind.color(&config.calendar));
			let settings = config.calendar.clone();

			let save =
				blocking::run(move || config.save(&baseline).map_err(|error| error.to_string()))
					.map(|v0| Message::System(SystemMessage::ConfigSaved(v0)));
			if !recolored {
				return save;
			}
			// Google gets the colors as saved. If it can't be reached, the
			// next calendar sync sends them.
			let send = move || {
				if let Err(error) = calendar::kind_labels::sync_saved(&settings) {
					log::warn!("could not send the block colors to Google: {error}");
				}
			};
			// `run` starts at once, so it is only called once the save is done.
			save.chain(
				Task::done(())
					.then(move |()| blocking::run(send.clone()))
					.discard(),
			)
		}
		SystemMessage::AudioStatusPolled => {
			if let audio::Status::Unavailable(reason) = state.audio.status() {
				state.audio_error = Some(reason);
			}

			Task::none()
		}
		SystemMessage::PanelCommandPolled => {
			let Some(command) = state
				.panel_command_rx
				.as_ref()
				.and_then(|rx| rx.try_recv().ok())
			else {
				return Task::none();
			};

			match command {
				PanelCommand::ToggleReservation => {
					state.config.views.panel_reserve_space =
						!state.config.views.panel_reserve_space;
					queue_save(state)
				}
				PanelCommand::Show => show_panel(state),
				// A hidden panel is shown by the daemon first, and takes the
				// keyboard as it opens, so there is nothing to focus yet.
				PanelCommand::Focus => match state.main_window {
					Some(id) => Task::done(Message::System(SystemMessage::PanelFocusRequested(id))),
					None => Task::none(),
				},
				PanelCommand::Hide => {
					let Some(id) = state.main_window else {
						return Task::none(); // already hidden
					};
					state.panel_expected_close = true;
					window::close(id)
				}
			}
		}
		SystemMessage::PanelFocusRequested(id) => window::gain_focus(id),
		SystemMessage::InboxAddedPolled => {
			let mut added = Vec::new();
			if let Some(rx) = state.inbox_added_rx.as_ref() {
				while let Ok(event) = rx.try_recv() {
					added.push(event);
				}
			}
			if added.is_empty() {
				return Task::none();
			}
			for event in added {
				state.calendar.replace_task(&event.id, &event);
			}
			refresh_week_after_write(state)
		}
		SystemMessage::WindowOpened(id) => {
			if state.editor_window == Some(id) {
				return Task::none();
			}
			state.main_window = Some(id);

			// The window opens at whatever size we last saved; once the
			// monitor size is known it is widened to the default fraction of
			// the screen. The height stays as the user left it.
			let measure = window::monitor_size(id)
				.map(move |size| Message::System(SystemMessage::MonitorSized(id, size)));

			// The calendar is the front page now, so it opens on the hour the
			// needle is at rather than on midnight.
			let scroll = ui::calendar::scroll_to_now(
				state.calendar.hour_height,
				state.config.calendar.day_end_minutes(),
			);

			// A sync only fetches what changed, so opening the app always catches up.
			let sync = if state.calendar.is_signed_in() {
				sync_calendar(state)
			} else {
				Task::none()
			};

			let notes = crate::notes::refresh(state);

			Task::batch([measure, sync, scroll, notes])
		}
		SystemMessage::MonitorSized(id, size) => {
			if state.main_window != Some(id) {
				return Task::none();
			}

			// Wayland never answers, but the panel measures the screen
			// itself, so a missing answer must not forget that.
			if size.is_some() {
				state.monitor_size = size;
			}
			if state.task_creation_window {
				return Task::none();
			}
			let Some(size) = size else {
				return Task::none();
			};

			// The panel is pinned to its configured width and the full height
			// of the monitor, and never widens to the default fraction.
			if let Some(sidebar) = &state.sidebar {
				let width =
					state.config.views.calendar_width(sidebar.width) + state.screen_margin_width();
				log::debug!("panel filling {}x{}", width, size.height);
				return window::resize(id, Size::new(width, size.height));
			}

			// Only a window that has never been sized gets the default
			// fraction. A width the user chose, or the one saved with the
			// editor open, must survive a relaunch.
			if state.config.window.width != Config::default().window.width
				|| state.config.views.calendar_width.is_some()
			{
				return Task::none();
			}

			let width = launch_width(size.width);
			let height = state.config.window.height;
			state.config.window.width = width;

			Task::batch([
				window::resize(id, Size::new(width, height)),
				queue_save(state),
			])
		}
		SystemMessage::WeekMonitorSized(id, size) => {
			if state.main_window != Some(id) || !state.range_view_active() {
				return Task::none();
			}
			if size.is_some() {
				state.monitor_size = size;
			}
			Task::none()
		}
		SystemMessage::WindowResized(id, size) => {
			if state.main_window != Some(id) {
				return Task::none();
			}

			state.main_size = size;
			if state.task_creation_window {
				return Task::none();
			}
			log::debug!("window is now {}x{}", size.width, size.height);

			// The panel's geometry is not the user's saved window, so it must
			// not be written back over it.
			if state.sidebar.is_some() {
				return Task::none();
			}

			state.config.window.width = size.width;
			state.config.window.height = size.height;

			queue_save(state)
		}
		SystemMessage::WindowScaleChanged(id) => window::scale_factor(id)
			.map(move |scale| Message::System(SystemMessage::WindowScaleFactor(id, scale))),
		SystemMessage::WindowScaleFactor(id, scale) => {
			state.scale_factors.insert(id, scale);
			Task::none()
		}
		SystemMessage::MonitorsChanged(monitors) => {
			state.monitors = monitors;
			// A set of monitors seen before brings back its own choices,
			// and a new one is saved with the current ones.
			match state.monitor_setup() {
				Some(setup) if state.config.views.monitors_connected(&setup) => queue_save(state),
				_ => Task::none(),
			}
		}
		SystemMessage::WindowClosed(id) => {
			state.scale_factors.remove(&id);
			if state.editor_window == Some(id) {
				state.editor_window = None;
				if state.life_panel_open() {
					// An area's page is in the main window, so it stays.
					if !state.life_area_open() {
						state.life.open = None;
					}
					state.life.beside = None;
					crate::life::close_habit(state);
					return Task::none();
				}
				// Overview visibility belongs to its toggle, even if the
				// compositor closes the floating surface. Reconciliation
				// recreates it while the panel is visible.
				if state.range_view_active() || state.day_plan_active() {
					return Task::none();
				}
				state.calendar.open_event = None;
				state.travel.open = None;
				state.calendar.edit_draft = None;
				state.calendar.detail_event = None;
				return crate::timeblocking::close(state);
			}
			if state.main_window == Some(id) {
				if state.panel_expected_close {
					state.panel_expected_close = false;
					state.main_window = None;
					// Closed to move it to another monitor.
					if std::mem::take(&mut state.panel_reopen) {
						return show_panel(state);
					}
					return Task::none();
				}
				// Closing the clock quits, even though a daemon would
				// otherwise keep running with no windows left.
				if !state.config.task_work.is_empty() {
					let config = state.config.clone();
					let baseline = std::mem::replace(&mut state.disk_config, config.clone());
					return blocking::run(move || config.save(&baseline)).then(|_| iced::exit());
				}
				return iced::exit();
			}

			if state.flash.as_ref().is_some_and(|flash| flash.window == id) {
				state.flash = None;
			}

			Task::none()
		}
		SystemMessage::FlashFinished => {
			let Some(flash) = state.flash.take() else {
				return Task::none();
			};

			window::close(flash.window)
		}
		SystemMessage::KeyPressed(key, modifiers) => on_key(state, key, modifiers),
		SystemMessage::OpenGoogleCalendar => {
			if let Err(error) = calendar::oauth::open_in_browser(calendar::WEB_URL) {
				state.calendar.error = Some(error);
			}
			Task::none()
		}
		SystemMessage::DockRequested => {
			if let Err(error) = crate::dock::launch::open_dock() {
				state.calendar.error = Some(format!("Could not open the dock: {error:#}"));
				return Task::none();
			}

			state.close_calendar_popup();
			let Some(id) = state.main_window else {
				return Task::none();
			};
			// The panel process stays up with its window hidden, so it can be
			// brought back by the dock.
			state.panel_expected_close = state.sidebar.is_some();
			state.panel_visible.store(false, Ordering::Relaxed);
			window::close(id)
		}
	}
}

/// Opens the side panel's window, unless it is open already.
fn show_panel(state: &mut State) -> Task<Message> {
	if state.main_window.is_some() {
		return Task::none(); // already visible
	}
	let Some(panel) = &state.panel_config else {
		return Task::none();
	};
	let settings = sidebar_settings(panel, &state.config.views);
	let (_id, open) = window::open(settings);
	open.map(|v0| Message::System(SystemMessage::WindowOpened(v0)))
}

/// Moves a visible side panel to the monitor its settings now name. Its
/// surface cannot change monitors, so it is closed and opened again there.
pub(crate) fn move_panel(state: &mut State) -> Task<Message> {
	if state.sidebar.is_none() || state.panel_expected_close {
		return Task::none();
	}
	let Some(id) = state.main_window else {
		return Task::none(); // hidden: it opens on the new monitor next time
	};
	state.panel_expected_close = true;
	state.panel_reopen = true;
	window::close(id)
}
