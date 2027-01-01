//! The rails of the picked timetables, left of the grid.

use super::*;

/// The timetables switched on, beside a day: a narrow rail each at the right
/// of the gutter, and the open hours of the one picked tinted across the grid.
#[derive(Debug, Clone, Default)]
pub(in crate::ui::calendar) struct Timetables {
	pub(in crate::ui::calendar) lanes: Vec<TimetableLane>,
	/// The timetable picked by clicking its rail, whose open hours are tinted
	/// and labelled.
	pub(in crate::ui::calendar) focus: Option<u64>,
}

/// One timetable's rail.
#[derive(Debug, Clone)]
pub(in crate::ui::calendar) struct TimetableLane {
	pub(in crate::ui::calendar) id: u64,
	pub(in crate::ui::calendar) color: Color,
	/// Where it is open, in minutes from the top of the day.
	pub(in crate::ui::calendar) runs: Vec<(i32, i32)>,
	/// Where it opens and closes, labelled `Library Hours, 9a`.
	pub(in crate::ui::calendar) marks: Vec<zenosyne_core::timetables::Mark>,
}

impl Timetables {
	/// The room the rails take at the right of the gutter.
	pub(in crate::ui::calendar) fn width(&self) -> f32 {
		zenosyne_core::timetables::rails_width(self.lanes.len())
	}

	pub(super) fn focused(&self) -> Option<&TimetableLane> {
		let id = self.focus?;
		self.lanes.iter().find(|lane| lane.id == id)
	}

	/// What the cached grid depends on: the rails, and the tint.
	pub(super) fn key(&self) -> u64 {
		use std::hash::{Hash, Hasher};
		let mut hasher = std::collections::hash_map::DefaultHasher::new();
		self.focus.hash(&mut hasher);
		for lane in &self.lanes {
			lane.id.hash(&mut hasher);
			lane.color.into_rgba8().hash(&mut hasher);
			lane.runs.hash(&mut hasher);
		}
		hasher.finish()
	}
}

/// How strongly a picked timetable tints its open hours.
pub(super) const TIMETABLE_TINT: f32 = 0.11;

impl DayCanvas {
	/// The timetables' rails, one narrow coloured bar for each open run,
	/// side by side at the right of the gutter. With one picked, the others
	/// step back.
	pub(super) fn draw_rails(&self, frame: &mut Frame) {
		use zenosyne_core::timetables::RAIL_WIDTH;
		let focus = self.timetables.focus;
		for (index, lane) in self.timetables.lanes.iter().enumerate() {
			let x = self.rail_x(index);
			let dim = focus.is_some_and(|id| id != lane.id);
			for &(from, to) in &lane.runs {
				let (top, bottom) = (self.y_of(from), self.y_of(to));
				frame.fill(
					&Path::rounded_rectangle(
						Point::new(x, top + 1.0),
						Size::new(RAIL_WIDTH, (bottom - top - 2.0).max(2.0)),
						(RAIL_WIDTH / 2.0).into(),
					),
					lane.color.scale_alpha(if dim { 0.32 } else { 1.0 }),
				);
			}
		}
	}

	/// Where the rail of the `index`th timetable starts.
	fn rail_x(&self, index: usize) -> f32 {
		use zenosyne_core::timetables::{RAIL_GAP, RAIL_WIDTH};
		self.gutter - self.timetables.width() + RAIL_GAP + index as f32 * (RAIL_WIDTH + RAIL_GAP)
	}

	/// The timetable whose rail is under `point`.
	pub(super) fn rail_at(&self, point: Point) -> Option<u64> {
		use zenosyne_core::timetables::{RAIL_GAP, RAIL_WIDTH};
		if point.x >= self.gutter {
			return None;
		}
		self.timetables
			.lanes
			.iter()
			.enumerate()
			.find(|(index, lane)| {
				let x = self.rail_x(*index);
				(x - RAIL_GAP / 2.0..x + RAIL_WIDTH + RAIL_GAP / 2.0).contains(&point.x)
					&& lane.runs.iter().any(|&(from, to)| {
						(self.y_of(from) - 3.0..=self.y_of(to) + 3.0).contains(&point.y)
					})
			})
			.map(|(_, lane)| lane.id)
	}

	/// The picked timetable's opening and closing times, and the hovered
	/// one's: a dashed line across the grid with the name and the time at
	/// its right end, `Library Hours, 9a`, the time in bold.
	pub(super) fn draw_timetable_marks(&self, frame: &mut Frame, hovered: Option<u64>) {
		let shown = self
			.timetables
			.lanes
			.iter()
			.filter(|lane| Some(lane.id) == self.timetables.focus || Some(lane.id) == hovered);
		for lane in shown {
			for mark in &lane.marks {
				let y = self.y_of(mark.minutes).clamp(0.0, frame.height());
				frame.stroke(
					&Path::line(Point::new(self.gutter, y), Point::new(frame.width(), y)),
					Stroke {
						style: Style::Solid(lane.color),
						width: 1.5,
						line_dash: canvas::LineDash {
							segments: &[5.0, 4.0],
							offset: 0,
						},
						..Stroke::default()
					},
				);
				self.draw_timetable_tag(frame, lane.color, mark, y);
			}
		}
	}

	/// A mark's label in a pill of the timetable's colour, above the line
	/// where it opens and below it where it closes, so it sits outside the
	/// open hours.
	fn draw_timetable_tag(
		&self,
		frame: &mut Frame,
		color: Color,
		mark: &zenosyne_core::timetables::Mark,
		y: f32,
	) {
		const BOLD: Font = Font {
			weight: iced::font::Weight::Bold,
			..Font::DEFAULT
		};
		let time = text_width_in(&mark.time, ALARM_PILL_TEXT, BOLD);
		let room = (frame.width() - self.gutter - ALARM_PILL_MARGIN * 2.0).max(24.0);
		let name = fit_line(&mark.name, ALARM_PILL_TEXT, (room - time - 12.0).max(0.0));
		let width = (text_width_of(&name, ALARM_PILL_TEXT) + time + 12.0).min(room);
		let above = mark.opens && y >= ALARM_PILL_HEIGHT + 2.0
			|| !mark.opens && y + ALARM_PILL_HEIGHT + 2.0 > frame.height();
		let pill = Rectangle {
			x: (frame.width() - width - ALARM_PILL_MARGIN).max(self.gutter),
			y: if above {
				y - ALARM_PILL_HEIGHT - 1.0
			} else {
				y + 2.0
			},
			width,
			height: ALARM_PILL_HEIGHT,
		};
		frame.fill(
			&Path::rounded_rectangle(pill.position(), pill.size(), 4.0.into()),
			color,
		);
		let text = |content: String, x: f32, font: Font| Text {
			content,
			position: Point::new(x, pill.center_y()),
			color: Color::WHITE,
			size: Pixels(ALARM_PILL_TEXT),
			font,
			align_y: iced::alignment::Vertical::Center,
			..Text::default()
		};
		let right = pill.x + pill.width - 6.0;
		fill_glyphs(frame, text(mark.time.clone(), right - time, BOLD));
		fill_glyphs(frame, text(name, pill.x + 6.0, Font::DEFAULT));
	}
}
