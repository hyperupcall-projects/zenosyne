//! Shared phone alarm and automation settings in the desktop settings page.

use crate::ui::button;
use iced::widget::{Space, column, container, mouse_area, rich_text, row, span, stack, text};
use iced::{Center, Element, Fill};
use zenosyne_core::reminders::Sound;
use zenosyne_core::sleep_alarms::{
	ALWAYS_PLAY_ALL_INFO, ALWAYS_PLAY_ALL_LABEL, FADE_IN_MAX_MS, FADE_IN_MIN_MS, FADE_IN_STEP_MS,
	PhoneMode, SleepAnchor, Vibration, fade_in_label, fade_in_ms,
};

use crate::app::{Message, State};
use crate::sleep_alarms::Action;

use super::layout::Metrics;
use super::settings::{choice, field, switch};

pub const INFO: &str = "Alarm settings sync to your phone, where the alarms ring. They follow your sleep schedule or current sleep target. Stopping a morning alarm records your wake-up time and cancels later alarms for that night, unless Always play all sleep alarms is on. Each alarm uses its own volume, independent of the phone’s alarm volume. Choose phone sounds, audio files and test alarms on your phone.";

fn msg(action: Action) -> Message {
	Message::SleepAlarms(action)
}

pub fn settings_section<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let mut body = column![].spacing(metrics.spacing);
	for alarm in &state.config.sleep_alarms.alarms {
		body = body.push(summary_row(
			alarm.timing_label(),
			", play ",
			alarm.sound.label().to_owned(),
			alarm.enabled,
			Action::Edit(alarm.id),
			metrics,
		));
	}
	body.push(super::controls::with_info(
		switch(
			ALWAYS_PLAY_ALL_LABEL,
			state.config.sleep_alarms.always_play_all,
			|on| msg(Action::AlwaysPlayAll(on)),
			metrics,
		),
		ALWAYS_PLAY_ALL_INFO,
		metrics.label(),
	))
	.push(
		button(text("Add sleep alarm").size(metrics.label()))
			.style(super::controls::primary)
			.on_press(msg(Action::Add)),
	)
	.into()
}

pub fn automation_section<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let mut groups = column![].spacing(metrics.spacing * 2.0);
	for anchor in SleepAnchor::ALL {
		let mut group = column![text(anchor.label()).size(metrics.label()).font(iced::Font {
			weight: iced::font::Weight::Bold,
			..iced::Font::DEFAULT
		})]
		.spacing(metrics.spacing);
		for rule in state
			.config
			.sleep_automations
			.rules
			.iter()
			.filter(|rule| rule.anchor == anchor)
		{
			group = group.push(summary_row(
				rule.timing_label(),
				", set mode to ",
				rule.mode.label().to_owned(),
				rule.enabled,
				Action::EditAutomation(rule.id),
				metrics,
			));
		}
		groups = groups.push(
			group.push(
				button(text("Add sleep automation").size(metrics.label()))
					.style(super::controls::primary)
					.on_press(msg(Action::AddAutomation(anchor))),
			),
		);
	}
	groups.into()
}

fn summary_row<'a>(
	timing: String,
	action: &'static str,
	target: String,
	enabled: bool,
	edit: Action,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let italic = iced::Font {
		style: iced::font::Style::Italic,
		..iced::Font::DEFAULT
	};
	let mut spans = vec![
		span("At "),
		span(timing).font(italic),
		span(action),
		span(target).font(italic),
	];
	if !enabled {
		spans.push(span(" · Off"));
	}
	row![
		rich_text::<(), _, _, _>(spans)
			.size(metrics.label())
			.width(Fill),
		button(text("Edit").size(metrics.label()))
			.style(super::controls::secondary)
			.on_press(msg(edit)),
	]
	.spacing(metrics.spacing)
	.align_y(Center)
	.into()
}

#[derive(Clone, Copy, PartialEq)]
struct Direction(i32, SleepAnchor);

impl std::fmt::Display for Direction {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(match self.0 {
			-1 => "Minutes before",
			1 => "Minutes after",
			_ => self.1.on_time_label(),
		})
	}
}

pub fn editor_overlay<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let Some(editor) = &state.sleep_alarm_editor else {
		return Space::new().into();
	};
	let (title, anchor, enabled, offset, fields) = if editor.automation {
		let Some(rule) = state
			.config
			.sleep_automations
			.rules
			.iter()
			.find(|rule| rule.id == editor.id)
		else {
			return Space::new().into();
		};
		(
			format!("Sleep automation · {}", rule.anchor.label()),
			rule.anchor,
			rule.enabled,
			rule.offset_minutes,
			column![choice(
				"Phone mode",
				PhoneMode::ALL.to_vec(),
				Some(rule.mode),
				|mode| msg(Action::Mode(mode)),
				metrics
			)],
		)
	} else {
		let Some(alarm) = state
			.config
			.sleep_alarms
			.alarms
			.iter()
			.find(|alarm| alarm.id == editor.id)
		else {
			return Space::new().into();
		};
		let mut sounds = Sound::builtin_choices();
		if !sounds.contains(&alarm.sound) {
			sounds.push(alarm.sound.clone());
		}
		let mut fields = column![
			choice(
				"Sound",
				sounds,
				Some(alarm.sound.clone()),
				|sound| msg(Action::Sound(sound)),
				metrics
			),
			field(
				format!("Volume · {}%", alarm.volume),
				super::controls::slider(0..=100_u8, alarm.volume.min(100), |volume| msg(
					Action::Volume(volume)
				))
				.into(),
				metrics,
			),
			switch(
				"Vibrate",
				alarm.vibrate,
				|on| msg(Action::Vibrate(on)),
				metrics
			),
		];
		if alarm.vibrate {
			fields = fields.push(choice(
				"Vibration",
				Vibration::ALL.to_vec(),
				Some(alarm.vibration),
				|strength| msg(Action::Vibration(strength)),
				metrics,
			));
		}
		fields = fields.push(switch(
			"Fade-in sound",
			alarm.fade_in,
			|on| msg(Action::FadeIn(on)),
			metrics,
		));
		if alarm.fade_in {
			let ms = fade_in_ms(alarm.fade_in_ms);
			fields = fields.push(field(
				fade_in_label(ms),
				super::controls::slider(FADE_IN_MIN_MS..=FADE_IN_MAX_MS, ms, |ms| {
					msg(Action::FadeInMs(ms))
				})
				.step(FADE_IN_STEP_MS)
				.into(),
				metrics,
			));
		}
		fields = fields.push(
			text("Alarms ring on your phone after settings sync. Choose phone sounds, audio files and test alarms there.")
				.size(metrics.label())
				.style(text::secondary),
		);
		(
			"Sleep alarm".to_owned(),
			SleepAnchor::WakeUp,
			alarm.enabled,
			alarm.offset_minutes,
			fields,
		)
	};
	let mut body = column![
		switch(
			"Enabled",
			enabled,
			|enabled| msg(Action::Enabled(enabled)),
			metrics
		),
		choice(
			anchor.relative_label(),
			[-1, 0, 1]
				.map(|direction| Direction(direction, anchor))
				.to_vec(),
			Some(Direction(offset.signum(), anchor)),
			|direction| msg(Action::Direction(direction.0)),
			metrics
		),
	]
	.spacing(metrics.spacing)
	.width(Fill);
	if offset != 0 {
		body = body.push(field(
			anchor.minutes_label(),
			super::controls::text_input("1–1440", &editor.minutes)
				.on_input(|value| msg(Action::Minutes(value)))
				.size(metrics.label())
				.into(),
			metrics,
		));
		if !editor
			.minutes
			.parse::<u32>()
			.is_ok_and(|minutes| (1..=1440).contains(&minutes))
		{
			body = body.push(
				text("Enter 1 to 1440 minutes.")
					.size(metrics.label())
					.style(text::danger),
			);
		}
	}
	body = body.push(fields.spacing(metrics.spacing).width(Fill));
	let delete = if editor.automation {
		Action::DeleteAutomation(editor.id)
	} else {
		Action::Delete(editor.id)
	};
	let chrome = metrics.icon_button() * 4.0 + metrics.spacing * 3.0 + metrics.padding * 4.0 + 10.0;
	let inset = metrics.padding;
	let panel = column![
		super::controls::inset_right(text(title).size(metrics.label() + 1.0), inset),
		container(super::controls::scroll_pane(body, iced::Padding::ZERO.right(inset)).width(Fill))
			.max_height((metrics.size.height - chrome).max(80.0)),
		super::controls::inset_right(
			row![
				button(text("Delete").size(metrics.label()))
					.style(super::controls::danger)
					.on_press(msg(delete)),
				Space::new().width(Fill),
				button(text("Done").size(metrics.label()))
					.style(super::controls::primary)
					.on_press(msg(Action::Close)),
			]
			.spacing(metrics.spacing)
			.align_y(Center),
			inset
		),
	]
	.spacing(metrics.spacing)
	.width(Fill);
	let card = mouse_area(
		container(panel)
			.padding(super::controls::edge_padding(inset))
			.width(Fill)
			.max_width(560)
			.style(super::controls::card_surface),
	)
	.on_press(Message::Ignored);
	let dismiss =
		mouse_area(container(Space::new()).width(Fill).height(Fill)).on_press(msg(Action::Close));
	stack![
		dismiss,
		container(card)
			.padding(metrics.padding)
			.center_x(Fill)
			.center_y(Fill)
	]
	.into()
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::{app, config::Config, theme::Catalog};
	use iced_test::{Simulator, core::Settings};

	#[test]
	fn desktop_sleep_alarm_controls_work_in_narrow_and_wide_panels() {
		for width in [180.0, 560.0] {
			let mut state = State::new(Config::default(), Catalog::built_in());
			let metrics = Metrics::of(iced::Size::new(width, 700.0));
			let mut ui = Simulator::with_size(
				Settings::default(),
				metrics.size,
				settings_section(&state, &metrics),
			);
			ui.click("Add sleep alarm").unwrap();
			let add = ui.into_messages().next().unwrap();
			assert!(matches!(add, Message::SleepAlarms(Action::Add)));
			let _ = app::update(&mut state, add);
			let id = state.config.sleep_alarms.alarms[0].id;
			let _ = app::update(&mut state, msg(Action::Direction(-1)));
			let _ = app::update(&mut state, msg(Action::Minutes("20".into())));
			let _ = app::update(&mut state, msg(Action::Volume(25)));
			let _ = app::update(&mut state, msg(Action::Enabled(false)));
			let mut ui = Simulator::with_size(
				Settings::default(),
				metrics.size,
				editor_overlay(&state, &metrics),
			);
			ui.click("Done").unwrap();
			let action = ui.into_messages().next().unwrap();
			let _ = app::update(&mut state, action);
			assert!(state.sleep_alarm_editor.is_none());
			assert_eq!(state.config.sleep_alarms.alarms[0].offset_minutes, -20);
			assert_eq!(state.config.sleep_alarms.alarms[0].volume, 25);
			assert!(!state.config.sleep_alarms.alarms[0].enabled);
			let mut ui = Simulator::with_size(
				Settings::default(),
				metrics.size,
				settings_section(&state, &metrics),
			);
			ui.click("Edit").unwrap();
			let action = ui.into_messages().next().unwrap();
			let _ = app::update(&mut state, action);
			assert_eq!(state.sleep_alarm_editor.as_ref().unwrap().id, id);
			let mut ui = Simulator::with_size(
				Settings::default(),
				metrics.size,
				editor_overlay(&state, &metrics),
			);
			ui.click("Delete").unwrap();
			let action = ui.into_messages().next().unwrap();
			let _ = app::update(&mut state, action);
			assert!(state.config.sleep_alarms.alarms.is_empty());
		}
	}

	#[test]
	fn vibration_and_fade_in_controls_show_only_while_switched_on() {
		let mut state = State::new(Config::default(), Catalog::built_in());
		let _ = app::update(&mut state, msg(Action::Add));
		let metrics = Metrics::of(iced::Size::new(560.0, 900.0));
		let mut ui = Simulator::with_size(
			Settings::default(),
			metrics.size,
			editor_overlay(&state, &metrics),
		);
		assert!(ui.find("Vibration").is_err());
		assert!(ui.find("Fade-in · 5 s").is_err());
		drop(ui);
		let _ = app::update(&mut state, msg(Action::Vibrate(true)));
		let _ = app::update(&mut state, msg(Action::Vibration(Vibration::Less)));
		let _ = app::update(&mut state, msg(Action::FadeIn(true)));
		// The slider's steps are half seconds; anything else is snapped.
		let _ = app::update(&mut state, msg(Action::FadeInMs(2_600)));
		let mut ui = Simulator::with_size(
			Settings::default(),
			metrics.size,
			editor_overlay(&state, &metrics),
		);
		assert!(ui.find("Vibration").is_ok());
		assert!(ui.find("Fade-in · 2.5 s").is_ok());
		drop(ui);
		let alarm = &state.config.sleep_alarms.alarms[0];
		assert_eq!(alarm.ringing_vibration(), Some(Vibration::Less));
		assert_eq!(alarm.ringing_fade_in_ms(), 2_500);
		// Switching off keeps the choices for next time.
		let _ = app::update(&mut state, msg(Action::Vibrate(false)));
		let _ = app::update(&mut state, msg(Action::FadeIn(false)));
		let alarm = &state.config.sleep_alarms.alarms[0];
		assert_eq!(alarm.ringing_vibration(), None);
		assert_eq!(alarm.ringing_fade_in_ms(), 0);
		assert_eq!(
			(alarm.vibration, alarm.fade_in_ms),
			(Vibration::Less, 2_500)
		);
	}

	#[test]
	fn sleep_automation_mode_and_timing_sync_independently_of_wake_up_rule() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("settings.sqlite3");
		let mut state = State::new(Config::default(), Catalog::built_in());
		let _ = app::update(&mut state, msg(Action::AddAutomation(SleepAnchor::Bedtime)));
		let _ = app::update(&mut state, msg(Action::Direction(-1)));
		let _ = app::update(&mut state, msg(Action::Minutes("20".into())));
		let metrics = Metrics::of(iced::Size::new(180.0, 700.0));
		let mut ui = Simulator::with_size(
			Settings::default(),
			metrics.size,
			editor_overlay(&state, &metrics),
		);
		ui.click("Zenosyne Bedtime").unwrap();
		let change = ui.into_messages().next().unwrap();
		let _ = app::update(&mut state, change);
		let _ = app::update(&mut state, msg(Action::AddAutomation(SleepAnchor::WakeUp)));
		zenosyne_core::settings::save(&path, &Config::default(), &state.config).unwrap();
		let phone = zenosyne_core::settings::load::<zenosyne_core::config::Config>(&path, |_| {})
			.unwrap()
			.value;
		let [bedtime, wake_up] = phone.sleep_automations.rules.as_slice() else {
			panic!("expected both sleep automations");
		};
		assert_eq!(bedtime.anchor, SleepAnchor::Bedtime);
		assert_eq!(bedtime.timing_label(), "T-20m");
		assert_eq!(bedtime.mode, PhoneMode::AlarmsOnly);
		assert_eq!(wake_up.anchor, SleepAnchor::WakeUp);
		assert_eq!(wake_up.timing_label(), "T-0");
		assert_eq!(wake_up.mode, PhoneMode::Off);
	}

	#[test]
	fn desktop_sleep_alarm_settings_can_be_read_and_edited_by_the_phone() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("settings.sqlite3");
		let mut state = State::new(Config::default(), Catalog::built_in());
		let _ = app::update(&mut state, msg(Action::Add));
		let _ = app::update(&mut state, msg(Action::Direction(1)));
		let _ = app::update(&mut state, msg(Action::Minutes("15".into())));
		let _ = app::update(&mut state, msg(Action::Volume(40)));
		zenosyne_core::settings::save(&path, &Config::default(), &state.config).unwrap();
		let phone = zenosyne_core::settings::load::<zenosyne_core::config::Config>(&path, |_| {})
			.unwrap()
			.value;
		assert_eq!(phone.sleep_alarms, state.config.sleep_alarms);
		zenosyne_core::settings::update(&path, |phone: &mut zenosyne_core::config::Config| {
			phone.sleep_alarms.alarms[0].enabled = false
		})
		.unwrap();
		let desktop = zenosyne_core::settings::load::<Config>(&path, |_| {})
			.unwrap()
			.value;
		assert!(!desktop.sleep_alarms.alarms[0].enabled);
		assert_eq!(desktop.sleep_alarms.alarms[0].offset_minutes, 15);
		assert_eq!(
			desktop.sleep_alarms.alarms[0].sound.label(),
			"Mobile device default"
		);
	}
}
