// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Jannis Scheibe <jannis@tadris.de>
//
// After FitoTrack's tests (see `super::super`).

use super::*;
use crate::fitness::activity::{AUTO, CYCLING, RUNNING};
use crate::fitness::intervals::tests::fast_and_slow;

const START: i64 = 1_900_000_000_000;

#[test]
fn live_elevation_uses_a_gps_height_above_sea_level() {
	let mut run = Run::new(CYCLING, Options::default());
	run.now(Event::Begin);
	assert_eq!(run.recorder.numbers(run.at()).elevation_m, None);
	let fix = run.fix(4.0);
	run.now(Event::Fix(fix));
	assert_eq!(
		run.recorder.numbers(run.at()).elevation_m,
		Some(80.0 - geo::sea_level(fix.lat, fix.lon))
	);
	let no_height = Fix { alt: None, ..fix };
	run.now(Event::Fix(no_height));
	assert_eq!(run.recorder.numbers(run.at()).elevation_m, None);
}

struct Run {
	recorder: Recorder,
	/// Seconds since the start, and meters north of it.
	second: i64,
	meters: f64,
}

fn setup(activity: &str, options: Options) -> Setup {
	Setup {
		id: "w".into(),
		activity: Activities::default().get(activity).clone(),
		options,
		..Setup::default()
	}
}

impl Run {
	fn new(activity: &str, options: Options) -> Self {
		Self::with(setup(activity, options))
	}

	fn with(setup: Setup) -> Self {
		Self {
			recorder: Recorder::new(setup, START),
			second: 0,
			meters: 0.0,
		}
	}

	fn at(&self) -> i64 {
		START + self.second * 1000
	}

	fn now(&mut self, event: Event) -> &mut Self {
		self.recorder.feed(self.at(), event);
		self
	}

	fn fix(&self, mps: f64) -> Fix {
		Fix {
			lat: 52.5 + self.meters / 111_270.0,
			lon: 13.4,
			alt: Some(80.0),
			acc: Some(5.0),
			speed: Some(mps),
			hpa: None,
		}
	}

	/// Moves for some seconds, with a position for each.
	fn go(&mut self, seconds: i64, mps: f64) -> &mut Self {
		for _ in 0..seconds {
			self.second += 1;
			self.meters += mps;
			let fix = self.fix(mps);
			self.now(Event::Fix(fix));
		}
		self
	}

	/// Lets time go by without a position.
	fn wait(&mut self, seconds: i64) -> &mut Self {
		for _ in 0..seconds {
			self.second += 1;
			self.now(Event::Tick);
		}
		self
	}

	fn said(&mut self) -> Vec<String> {
		self.recorder
			.take_output()
			.into_iter()
			.map(|output| match output {
				Output::Say(text) | Output::Count(text) => text,
			})
			.collect()
	}

	fn finish(&self) -> Option<(Workout, Track)> {
		self.recorder.finish(&Activities::default())
	}
}

fn quiet() -> Options {
	Options {
		voice: Voice {
			actions: false,
			gps: false,
			..Voice::default()
		},
		..Options::default()
	}
}

#[test]
fn a_run_is_recorded_from_its_start_to_its_stop() {
	let mut run = Run::new(RUNNING, Options::default());
	run.go(3, 0.0)
		.now(Event::Begin)
		.go(600, 3.0)
		.now(Event::Stop);
	assert_eq!(run.said(), ["Workout started.", "Workout stopped."]);
	let (workout, track) = run.finish().unwrap();
	assert_eq!(workout.id, "w");
	assert_eq!(workout.total_ms(), 600_000);
	assert_eq!(workout.active_ms, 600_000);
	assert!(
		(workout.distance_m - 1800.0).abs() < 8.0,
		"{}",
		workout.distance_m
	);
	assert_eq!(track.samples[0].t, 0);
	assert!(track.pauses.is_empty());
	// 80 m above the ellipsoid are some 40 m above the sea in Berlin.
	assert!((38.0..44.0).contains(&track.samples[5].height.unwrap()));
	// Points are at least the activity's distance apart.
	assert!(track.samples.len() < 320, "{}", track.samples.len());
}

#[test]
fn nothing_is_kept_before_it_begins_or_after_it_ends() {
	let mut run = Run::new(RUNNING, quiet());
	run.go(50, 3.0);
	assert_eq!(run.recorder.phase(), Phase::Ready);
	assert_eq!(run.recorder.numbers(run.at()), Numbers::default());
	run.now(Event::Begin)
		.go(60, 3.0)
		.now(Event::Stop)
		.go(60, 3.0);
	let (workout, _) = run.finish().unwrap();
	assert_eq!(workout.total_ms(), 60_000);
	assert!((workout.distance_m - 180.0).abs() < 8.0);
	assert_eq!(run.recorder.phase(), Phase::Stopped);
}

#[test]
fn standing_still_pauses_and_moving_goes_on() {
	let mut run = Run::new(RUNNING, Options::default());
	run.now(Event::Begin).go(60, 3.0).go(100, 0.0);
	assert_eq!(run.recorder.phase(), Phase::AutoPaused);
	let paused = run.recorder.numbers(run.at());
	run.go(60, 3.0).now(Event::Stop);
	assert_eq!(
		run.said(),
		[
			"Workout started.",
			"Workout paused.",
			"Workout resumed.",
			"Workout stopped."
		]
	);
	let (workout, track) = run.finish().unwrap();
	assert_eq!(track.pauses.len(), 1);
	assert!(!track.pauses[0].by_hand);
	// Ten seconds went by before it was sure, and two until it had moved.
	assert!(
		(workout.pause_ms() - 92_000).abs() <= 2000,
		"{}",
		workout.pause_ms()
	);
	assert!((paused.active_ms - 69_000).abs() <= 1000, "{paused:?}");
	assert!(
		(workout.distance_m - 360.0).abs() < 8.0,
		"{}",
		workout.distance_m
	);
}

#[test]
fn without_auto_pause_it_runs_on() {
	let mut run = Run::new(
		RUNNING,
		Options {
			auto_pause: false,
			..quiet()
		},
	);
	run.now(Event::Begin).go(60, 3.0).go(100, 0.0);
	assert_eq!(run.recorder.phase(), Phase::Running);
	assert_eq!(run.recorder.numbers(run.at()).active_ms, 160_000);
}

#[test]
fn a_tunnel_is_no_pause() {
	let mut run = Run::new(RUNNING, Options::default());
	run.now(Event::Begin).go(60, 3.0).wait(60);
	assert_eq!(run.recorder.phase(), Phase::Running);
	assert_eq!(run.recorder.state(run.at()).signal, Signal::Lost);
	assert_eq!(run.recorder.numbers(run.at()).speed, 0.0);
	run.meters += 180.0;
	run.go(10, 3.0).now(Event::Stop);
	assert_eq!(
		run.said(),
		[
			"Workout started.",
			"GPS signal lost.",
			"GPS signal found.",
			"Workout stopped."
		]
	);
	let (workout, _) = run.finish().unwrap();
	assert_eq!(workout.pause_ms(), 0);
	assert!(
		(workout.distance_m - 390.0).abs() < 8.0,
		"{}",
		workout.distance_m
	);
}

#[test]
fn the_way_during_a_pause_by_hand_does_not_count() {
	let mut run = Run::new(RUNNING, quiet());
	run.now(Event::Begin).go(60, 3.0).now(Event::Pause);
	assert_eq!(run.recorder.phase(), Phase::Paused);
	run.go(100, 10.0);
	assert_eq!(run.recorder.phase(), Phase::Paused);
	run.now(Event::Resume).go(60, 3.0).now(Event::Stop);
	let (workout, track) = run.finish().unwrap();
	assert!(
		(workout.distance_m - 360.0).abs() < 8.0,
		"{}",
		workout.distance_m
	);
	assert_eq!(workout.pause_ms(), 100_000);
	assert!(track.pauses[0].by_hand);
	let live = run.recorder.numbers(run.at()).distance_m;
	assert!((live - workout.distance_m).abs() < 1.0);
}

#[test]
fn pausing_by_hand_while_standing_still_keeps_both_pauses() {
	let mut run = Run::new(RUNNING, quiet());
	run.now(Event::Begin)
		.go(60, 3.0)
		.go(30, 0.0)
		.now(Event::Pause)
		.wait(30);
	run.now(Event::Resume).go(60, 3.0).now(Event::Stop);
	let (workout, track) = run.finish().unwrap();
	assert_eq!(track.pauses.len(), 2);
	assert!(
		(workout.pause_ms() - 51_000).abs() <= 1000,
		"{}",
		workout.pause_ms()
	);
}

#[test]
fn it_stops_by_itself_and_leaves_the_last_pause_out() {
	let mut run = Run::new(
		RUNNING,
		Options {
			auto_stop_minutes: 5,
			..quiet()
		},
	);
	run.now(Event::Begin).go(120, 3.0).go(400, 0.0);
	assert_eq!(run.recorder.phase(), Phase::Stopped);
	let (workout, track) = run.finish().unwrap();
	assert!(
		(workout.total_ms() - 129_000).abs() <= 2000,
		"{}",
		workout.total_ms()
	);
	assert!(track.pauses.is_empty());
}

#[test]
fn what_is_due_happens_on_time_however_late_it_is_asked() {
	let options = Options {
		auto_stop_minutes: 5,
		..quiet()
	};
	let mut often = Run::new(RUNNING, options.clone());
	often.now(Event::Begin).go(120, 3.0).go(9, 0.0);
	let mut rarely = Run::new(RUNNING, options);
	rarely.now(Event::Begin).go(120, 3.0).go(9, 0.0);
	often.wait(4000);
	rarely.second += 4000;
	rarely.now(Event::Tick);
	assert_eq!(often.finish(), rarely.finish());
	assert!(often.finish().is_some());
}

#[test]
fn a_recording_with_no_way_in_it_is_not_kept() {
	let mut run = Run::new(CYCLING, quiet());
	run.now(Event::Begin).wait(60).now(Event::Stop);
	assert_eq!(run.finish(), None);
	// Neither is one that never began.
	let mut run = Run::new(CYCLING, quiet());
	run.go(10, 3.0).now(Event::Stop);
	assert_eq!(run.finish(), None);
}

#[test]
fn time_never_goes_back() {
	let mut run = Run::new(RUNNING, quiet());
	run.now(Event::Begin).go(60, 3.0);
	let fix = run.fix(3.0);
	run.recorder.feed(START - 1_000_000, Event::Fix(fix));
	run.go(60, 3.0).now(Event::Stop);
	let (_, track) = run.finish().unwrap();
	assert!(track.samples.windows(2).all(|pair| pair[0].t < pair[1].t));
}

#[test]
fn impossible_and_useless_positions_are_passed_over() {
	let mut run = Run::new(RUNNING, quiet());
	run.now(Event::Begin).go(20, 3.0);
	for (lat, lon, acc) in [
		(f64::NAN, 13.4, 5.0),
		(95.0, 13.4, 5.0),
		(53.5, 13.4, 900.0),
	] {
		run.now(Event::Fix(Fix {
			lat,
			lon,
			acc: Some(acc),
			..Fix::default()
		}));
	}
	run.go(20, 3.0).now(Event::Stop);
	let (workout, _) = run.finish().unwrap();
	assert!(workout.distance_m < 125.0, "{}", workout.distance_m);
}

#[test]
fn a_workout_waits_for_its_countdown() {
	let mut run = Run::new(RUNNING, quiet());
	run.now(Event::Wait {
		mode: StartMode::Instant,
		seconds: 20,
	});
	assert_eq!(run.recorder.state(run.at()).countdown, Some(20));
	run.wait(19);
	assert_eq!(run.recorder.phase(), Phase::Waiting);
	run.wait(1);
	assert_eq!(run.recorder.phase(), Phase::Running);
	assert_eq!(
		run.said(),
		[
			"20 seconds",
			"15 seconds",
			"10",
			"9",
			"8",
			"7",
			"6",
			"5",
			"4",
			"3",
			"2",
			"1"
		]
	);
}

#[test]
fn a_countdown_can_be_called_off() {
	let mut run = Run::new(RUNNING, quiet());
	run.now(Event::Wait {
		mode: StartMode::Instant,
		seconds: 5,
	});
	run.wait(2).now(Event::Unwait).wait(10);
	assert_eq!(run.recorder.phase(), Phase::Ready);
	assert_eq!(run.recorder.state(run.at()).countdown, None);
}

#[test]
fn a_workout_can_wait_for_gps_or_for_moving() {
	let mut run = Run::new(RUNNING, quiet());
	run.now(Event::Wait {
		mode: StartMode::Gps,
		seconds: 0,
	});
	let rough = Fix {
		acc: Some(60.0),
		..run.fix(0.0)
	};
	run.second += 1;
	run.now(Event::Fix(rough)).wait(5);
	assert_eq!(run.recorder.phase(), Phase::Waiting);
	assert_eq!(run.recorder.state(run.at()).signal, Signal::Weak);
	run.go(1, 0.0);
	assert_eq!(run.recorder.phase(), Phase::Running);

	let mut run = Run::new(RUNNING, quiet());
	run.now(Event::Wait {
		mode: StartMode::Move,
		seconds: 0,
	});
	run.go(60, 0.0);
	assert_eq!(run.recorder.phase(), Phase::Waiting);
	run.go(6, 3.0);
	assert_eq!(run.recorder.phase(), Phase::Waiting);
	run.go(2, 3.0);
	assert_eq!(run.recorder.phase(), Phase::Running);
}

#[test]
fn announcements_come_by_time_and_by_distance() {
	let mut run = Run::new(
		RUNNING,
		Options {
			voice: Voice {
				actions: false,
				every_minutes: 5,
				every_distance: 1.0,
				say: vec![Info::Duration, Info::Distance],
				..Voice::default()
			},
			..Options::default()
		},
	);
	run.now(Event::Begin).go(620, 3.0);
	let said = run.said();
	assert_eq!(said.len(), 3, "{said:?}");
	assert!(
		said[0].starts_with("Duration: 5 minutes. Distance: 89"),
		"{}",
		said[0]
	);
	assert!(
		said[1].starts_with("Duration: 5 minutes. Distance: 1 kilometer"),
		"{}",
		said[1]
	);
	assert!(said[2].starts_with("Duration: 10 minutes."), "{}", said[2]);
}

#[test]
fn a_pace_out_of_bounds_is_mentioned_now_and_then() {
	let mut run = Run::new(
		RUNNING,
		Options {
			voice: Voice {
				actions: false,
				warn_slow: true,
				warn_fast: true,
				..Voice::default()
			},
			..Options::default()
		},
	);
	run.now(Event::Begin).go(35, 2.5);
	assert!(run.said().is_empty());
	run.go(25, 4.0);
	let said = run.said();
	assert_eq!(said.len(), 3, "{said:?}");
	assert_eq!(said[0], "Too fast. Current speed: 14 kilometers per hour.");
	run.go(9, 1.5);
	assert!(run.said()[0].starts_with("Too slow."));
}

#[test]
fn intervals_are_named_and_marked() {
	let mut run = Run::with(Setup {
		intervals: Some(fast_and_slow()),
		..setup(RUNNING, quiet())
	});
	run.now(Event::Begin).go(100, 3.0);
	assert_eq!(run.said(), ["Fast.", "Slow.", "Fast."]);
	let state = run.recorder.state(run.at());
	assert_eq!(state.interval, Some(("Fast".into(), 20_000)));
	run.now(Event::Stop);
	let (_, track) = run.finish().unwrap();
	let marks: Vec<i64> = track.marks.iter().map(|mark| mark.t).collect();
	assert_eq!(marks, [0, 30_000, 90_000]);
}

#[test]
fn intervals_wait_during_pauses_if_they_are_told_to() {
	for (in_pauses, expected) in [(true, 2), (false, 1)] {
		let mut run = Run::with(Setup {
			intervals: Some(fast_and_slow()),
			..setup(
				RUNNING,
				Options {
					intervals_in_pauses: in_pauses,
					..quiet()
				},
			)
		});
		run.now(Event::Begin).go(20, 3.0).now(Event::Pause).wait(60);
		assert_eq!(run.said().len(), expected, "{in_pauses}");
	}
}

#[test]
fn an_interval_set_can_be_chosen_on_the_way() {
	let mut run = Run::new(RUNNING, quiet());
	run.now(Event::Begin).go(100, 3.0).now(Event::Intervals {
		set: Some(fast_and_slow()),
	});
	run.go(35, 3.0);
	assert_eq!(run.said(), ["Fast.", "Slow."]);
	run.now(Event::Intervals { set: None }).go(100, 3.0);
	assert!(run.said().is_empty());
}

#[test]
fn heart_rate_and_steps_are_kept_while_it_runs() {
	let mut run = Run::new(RUNNING, quiet());
	run.now(Event::Heart { bpm: 90 }).now(Event::Begin);
	for _ in 0..60 {
		run.go(1, 3.0);
		run.now(Event::Steps { n: 3 });
		run.now(Event::Heart { bpm: 150 });
	}
	let numbers = run.recorder.numbers(run.at());
	assert_eq!((numbers.heart, numbers.repetitions), (Some(150), 180));
	assert!((numbers.cadence - 180.0).abs() < 5.0, "{}", numbers.cadence);
	run.now(Event::HeartSensor {
		state: Sensor::Away,
	});
	assert_eq!(run.recorder.numbers(run.at()).heart, None);
	run.now(Event::Pause)
		.now(Event::Steps { n: 500 })
		.wait(10)
		.now(Event::Stop);
	let (workout, _) = run.finish().unwrap();
	assert_eq!(workout.repetitions, 180);
	assert_eq!((workout.heart_mean, workout.heart_max), (150.0, 150.0));
}

#[test]
fn the_speed_can_be_averaged() {
	let mut run = Run::new(
		RUNNING,
		Options {
			speed_seconds: 15,
			..quiet()
		},
	);
	run.now(Event::Begin).go(60, 3.0);
	let mut wild = run.fix(20.0);
	run.second += 1;
	run.meters += 3.0;
	wild.lat = run.fix(20.0).lat;
	run.now(Event::Fix(wild));
	let speed = run.recorder.numbers(run.at()).speed;
	assert!((2.7..3.3).contains(&speed), "{speed}");
}

#[test]
fn a_finished_workout_can_go_on() {
	let mut run = Run::new(RUNNING, quiet());
	run.now(Event::Begin).go(300, 3.0).now(Event::Stop);
	let (mut workout, track) = run.finish().unwrap();
	workout.comment = "Along the river".into();
	let mut again = Run::with(Setup {
		resumed: Some(Box::new((workout.clone(), track))),
		..setup(RUNNING, quiet())
	});
	again.second = 900;
	again.meters = 5000.0;
	again.recorder = Recorder::new(again.recorder.setup().clone(), again.at());
	again.now(Event::Begin);
	assert!((again.recorder.numbers(again.at()).distance_m - workout.distance_m).abs() < 0.1);
	again.go(300, 3.0).now(Event::Stop);
	let (longer, _) = again.finish().unwrap();
	assert_eq!(
		(longer.id.as_str(), longer.comment.as_str()),
		("w", "Along the river")
	);
	assert_eq!(longer.total_ms(), 1_200_000);
	assert_eq!(longer.active_ms, 600_000);
	assert!(
		(longer.distance_m - 1800.0).abs() < 15.0,
		"{}",
		longer.distance_m
	);
}

fn alone() -> Options {
	Options {
		alone: true,
		..quiet()
	}
}

#[test]
fn a_recording_nobody_started_is_kept_when_it_went_somewhere() {
	let mut run = Run::new(AUTO, alone());
	run.now(Event::Begin).go(600, 1.4);
	// Nobody knows yet what it is, but not that it took no effort.
	let so_far = run.recorder.numbers(START + 600_000).energy_kcal;
	assert!((20.0..80.0).contains(&so_far), "{so_far}");
	run.go(600, 0.0);
	assert_eq!(run.recorder.phase(), Phase::Stopped);
	let (workout, _) = run.finish().unwrap();
	assert_eq!(workout.activity, "walking");
	assert_eq!(workout.origin, Origin::Automatic);
	assert!(workout.energy_kcal > 20.0);
}

#[test]
fn a_recording_nobody_started_gives_up_indoors() {
	let mut run = Run::new(AUTO, alone());
	run.now(Event::Begin).wait(61);
	assert_eq!(run.recorder.phase(), Phase::Stopped);
	assert_eq!(run.finish(), None);
	let mut run = Run::new(AUTO, alone());
	run.now(Event::Begin).go(30, 1.4).go(31, 0.0);
	assert_eq!(run.recorder.phase(), Phase::Stopped);
	assert_eq!(run.finish(), None);
	// The signal goes for a minute, as when someone comes home.
	let mut run = Run::new(AUTO, alone());
	run.now(Event::Begin).go(300, 1.4).wait(61);
	assert_eq!(run.recorder.phase(), Phase::Stopped);
	assert!(run.finish().is_some());
}

#[test]
fn an_activity_is_told_from_its_numbers() {
	let workout = |mps: f64, steps_per_minute: i64, climb: f64| Workout {
		active_ms: 3_600_000,
		distance_m: mps * 3600.0,
		repetitions: steps_per_minute * 60,
		ascent_m: climb,
		..Workout::default()
	};
	assert_eq!(classify(&workout(3.0, 160, 0.0)), "running");
	assert_eq!(classify(&workout(5.0, 0, 100.0)), "cycling");
	assert_eq!(classify(&workout(1.4, 110, 20.0)), "walking");
	assert_eq!(classify(&workout(1.2, 110, 300.0)), "hiking");
}

#[test]
fn the_notification_says_how_it_goes() {
	let mut run = Run::new(RUNNING, quiet());
	assert_eq!(
		run.recorder.notice(START),
		("Running".into(), "Ready to start".into())
	);
	run.now(Event::Begin).go(60, 3.0);
	let (title, text) = run.recorder.notice(run.at());
	assert_eq!(title, "Running · 01:00");
	assert!(text.ends_with(" m · 10.8 km/h"), "{text}");
}

#[test]
fn events_are_written_as_the_phone_sends_them() {
	let read = |text: &str| serde_json::from_str::<Event>(text).unwrap();
	assert_eq!(read(r#"{"k":"tick"}"#), Event::Tick);
	assert_eq!(
		read(r#"{"k":"fix","lat":52.5,"lon":13.4,"acc":4.5}"#),
		Event::Fix(Fix {
			lat: 52.5,
			lon: 13.4,
			acc: Some(4.5),
			..Fix::default()
		})
	);
	assert_eq!(
		read(r#"{"k":"heart","bpm":130}"#),
		Event::Heart { bpm: 130 }
	);
	assert_eq!(
		read(r#"{"k":"heart_sensor","state":"connected"}"#),
		Event::HeartSensor {
			state: Sensor::Connected
		}
	);
	assert_eq!(
		serde_json::to_string(&Output::Say("Hi".into())).unwrap(),
		r#"{"say":"Hi"}"#
	);
}

#[test]
fn a_phone_that_says_it_stands_still_all_along_still_has_speeds() {
	let mut run = Run::new(RUNNING, Options::default());
	run.now(Event::Begin);
	for _ in 0..60 {
		run.second += 1;
		run.meters += 3.0;
		let fix = run.fix(0.0);
		run.now(Event::Fix(fix));
	}
	run.now(Event::Stop);
	let (workout, track) = run.recorder.finish(&Activities::default()).unwrap();
	assert!(
		(workout.top_speed - 3.0).abs() < 1.5,
		"{}",
		workout.top_speed
	);
	assert!(track.samples.iter().all(|sample| sample.speed > 0.0));
}
