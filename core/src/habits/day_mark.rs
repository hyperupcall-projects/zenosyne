//! What a day's mark on the habit list shows. It is worked out here once, so
//! the desktop and the phone only draw it, and draw the same thing.

use chrono::NaiveDate;

use super::{Habit, Icons, Kind, Status, format_amount};

/// The color a part of a mark is drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
	/// The habit's own color.
	Habit,
	Quiet,
	/// A slip on a "No" habit, the one mark that stands out.
	Slip,
}

/// An emoji-style face, drawn so it does not depend on the fonts installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
	Happy,
	Disappointed,
	Question,
}

/// One part of a mark, placed from the centre of the mark's box.
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
	/// A stroke through `points`, with round ends and joins.
	Line {
		points: &'static [(f32, f32)],
		tone: Tone,
		width: f32,
	},
	/// Text centred on `at`.
	Text {
		content: String,
		at: (f32, f32),
		tone: Tone,
		size: f32,
	},
	/// A face, filled in `tone`.
	Face { face: Face, tone: Tone },
}

const CHECK: &[(f32, f32)] = &[(-5.5, 0.5), (-1.5, 4.5), (5.5, -4.0)];
const SLIP: [&[(f32, f32)]; 2] = [&[(-4.5, -4.5), (4.5, 4.5)], &[(4.5, -4.5), (-4.5, 4.5)]];
const CROSS: [&[(f32, f32)]; 2] = [&[(-4.0, -4.0), (4.0, 4.0)], &[(4.0, -4.0), (-4.0, 4.0)]];
const DASH: &[(f32, f32)] = &[(-3.0, 0.0), (3.0, 0.0)];
const SKIP: [&[(f32, f32)]; 2] = [
	&[(-5.5, -4.5), (-0.5, 0.0), (-5.5, 4.5)],
	&[(0.5, -4.5), (5.5, 0.0), (0.5, 4.5)],
];

/// What a day's mark shows.
#[derive(Debug, Clone, PartialEq)]
pub struct DayMark {
	pub status: Status,
	pub goal: u32,
	pub question_marks: bool,
	pub icons: Icons,
	pub kind: Kind,
	/// How many times it was done, shown when more than once.
	pub times: u32,
	/// On a "No" habit: how many times it was resisted, shown on a clean day.
	pub resisted: u32,
	/// The number recorded for the day.
	pub value: Option<f64>,
}

impl DayMark {
	pub fn of(habit: &Habit, status: Status, day: NaiveDate) -> Self {
		Self {
			status,
			goal: habit.frequency.per_day(),
			question_marks: habit.question_marks,
			icons: habit.icons,
			kind: habit.kind,
			times: habit.times_on(day),
			resisted: habit.resisted_on(day),
			value: habit.measure.as_ref().and(habit.value_on(day)),
		}
	}

	/// A sample of one status, for the form's icon choice.
	pub fn sample(status: Status, icons: Icons) -> Self {
		Self {
			status,
			goal: 1,
			question_marks: false,
			icons,
			kind: Kind::Yes,
			times: 0,
			resisted: 0,
			value: None,
		}
	}

	/// What is drawn, in order: the day's counts and value around the
	/// centre, then its face or glyph.
	pub fn parts(&self) -> Vec<Part> {
		let text = |content: String, at: (f32, f32), tone: Tone, size: f32| Part::Text {
			content,
			at,
			tone,
			size,
		};
		let line = |points: &'static [(f32, f32)], tone: Tone, width: f32| Part::Line {
			points,
			tone,
			width,
		};
		let mut parts = Vec::new();
		// Doing it again is worth noting, however little it changes the score.
		if self.times > 1 && self.status == Status::Yes {
			parts.push(text(
				format!("×{}", self.times),
				(0.0, 13.0),
				Tone::Habit,
				9.0,
			));
		}
		if let Some(value) = self.value {
			parts.push(text(format_amount(value), (0.0, -16.0), Tone::Habit, 9.0));
		}
		// As is holding back, however little it changes the score. A day that
		// slipped shows its slips beside however many times it held back.
		match self.status {
			Status::Clean if self.resisted > 0 => {
				parts.push(text(
					format!("+{}", self.resisted),
					(0.0, 13.0),
					Tone::Habit,
					9.0,
				));
			}
			Status::Slipped(slips) => {
				let slips = format!("+{}", slips.max(self.times));
				if self.resisted > 0 {
					parts.push(text(
						format!("+{}", self.resisted),
						(-8.0, 13.0),
						Tone::Habit,
						9.0,
					));
					parts.push(text(slips, (8.0, 13.0), Tone::Slip, 9.0));
				} else {
					parts.push(text(slips, (0.0, 13.0), Tone::Slip, 9.0));
				}
			}
			_ => {}
		}
		if self.icons == Icons::Faces
			&& let Some((face, tone)) = self.face()
		{
			parts.push(Part::Face { face, tone });
			return parts;
		}
		match self.status {
			Status::Clean | Status::Yes => parts.push(line(CHECK, Tone::Habit, 2.6)),
			// Doing what was meant to be avoided is the one mark that stands out.
			Status::Slipped(_) => parts.extend(SLIP.map(|points| line(points, Tone::Slip, 2.6))),
			// Before a "No" habit began there is nothing to judge.
			Status::Unknown if self.kind == Kind::No && !self.question_marks => {
				parts.push(line(DASH, Tone::Quiet, 2.0));
			}
			// Covered by an earlier repetition: Loop's quieter check.
			Status::Auto => parts.push(line(CHECK, Tone::Quiet, 2.2)),
			Status::Partial(reps) => {
				parts.push(text(
					format!("{reps}/{}", self.goal),
					(0.0, 0.0),
					Tone::Habit,
					12.0,
				));
			}
			Status::Skip => parts.extend(SKIP.map(|points| line(points, Tone::Habit, 2.2))),
			Status::Unknown if self.question_marks => {
				parts.push(text("?".to_owned(), (0.0, 0.0), Tone::Quiet, 15.0));
			}
			Status::No | Status::Unknown => {
				parts.extend(CROSS.map(|points| line(points, Tone::Quiet, 2.0)));
			}
		}
		parts
	}

	/// The face a day shows, and its tone. A partial count says something a
	/// face cannot, so it keeps what it always shows.
	fn face(&self) -> Option<(Face, Tone)> {
		match self.status {
			Status::Yes | Status::Clean => Some((Face::Happy, Tone::Habit)),
			Status::Auto => Some((Face::Happy, Tone::Quiet)),
			Status::Slipped(_) => Some((Face::Disappointed, Tone::Slip)),
			Status::Skip => Some((Face::Question, Tone::Habit)),
			Status::No => Some((Face::Disappointed, Tone::Quiet)),
			Status::Unknown if self.question_marks => Some((Face::Question, Tone::Quiet)),
			Status::Unknown if self.kind == Kind::No => None,
			Status::Unknown => Some((Face::Disappointed, Tone::Quiet)),
			Status::Partial(_) => None,
		}
	}
}
