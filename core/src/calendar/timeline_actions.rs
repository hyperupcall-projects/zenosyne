//! Labels and sizing shared by the native and webview timeline controls.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
	Task { completed: bool },
	Habit { completed: bool },
	TimeBlock,
	Event,
	Sleep,
}

pub const HEIGHT: f32 = 22.0;
pub const MENU_WIDTH: f32 = 22.0;
pub const INSET: f32 = 2.0;
pub const PRIMARY_MIN_WIDTH: f32 = 128.0;
/// The room a task's ring takes before its words, as on the Tasks page.
pub const RING_LANE: f32 = 24.0;
pub const RING_SIZE: f32 = 16.0;
/// A task narrower than this has no ring, and is finished from its menu. The
/// phone's stylesheet writes the same width.
pub const RING_MIN_WIDTH: f32 = 90.0;
pub const TEXT_SIZE: f32 = 11.0;
pub const TEXT_WEIGHT: u16 = 500;
pub const PADDING: f32 = 4.0;
pub const GLYPH_SIZE: f32 = 10.0;
pub const GLYPH_GAP: f32 = 3.0;
pub const CHECK_PATH: &str = "M4 12 L9 17 L20 6";
pub const EDIT_PATH: &str = "M4 20 L5 16 L16.5 4.5 L19.5 7.5 L8 19 Z M14.5 6.5 L17.5 9.5";

impl Kind {
	pub fn is_task(self) -> bool {
		matches!(self, Self::Task { .. })
	}

	pub fn shows_check(self) -> bool {
		matches!(
			self,
			Self::Task { completed: true } | Self::Habit { completed: true }
		)
	}

	pub fn primary(self) -> Option<&'static str> {
		match self {
			Self::Task { .. } => Some("Done"),
			Self::Habit { completed: false } => Some("Execute"),
			Self::Habit { completed: true } => Some("Executed"),
			Self::TimeBlock => Some("Focus"),
			Self::Event => None,
			Self::Sleep => Some("Record"),
		}
	}

	/// The width of the button beside the menu. A task has its ring instead,
	/// on the left.
	pub fn primary_width(self) -> f32 {
		self.primary()
			.filter(|_| !self.is_task())
			.map_or(0.0, |label| {
				let glyph = if self.shows_check() {
					GLYPH_SIZE + GLYPH_GAP
				} else {
					0.0
				};
				(crate::fonts::text_width(label, TEXT_SIZE, TEXT_WEIGHT) + 2.0 * PADDING + glyph)
					.ceil()
			})
	}

	/// Whether the first action is drawn on the block, as a button or a ring,
	/// rather than in its menu.
	pub fn show_primary(self, width: f32) -> bool {
		let least = if self.is_task() {
			RING_MIN_WIDTH
		} else {
			PRIMARY_MIN_WIDTH
		};
		self.primary().is_some() && width >= least
	}

	/// How far a task's ring moves its words right.
	pub fn ring_lane(self, width: f32) -> f32 {
		if self.is_task() && self.show_primary(width) {
			RING_LANE
		} else {
			0.0
		}
	}

	pub fn controls_width(self, width: f32) -> f32 {
		let primary = if self.show_primary(width) {
			self.primary_width()
		} else {
			0.0
		};
		(primary + MENU_WIDTH + INSET * 2.0).min(width.max(0.0))
	}
}
