//! The quiet sounds the interface makes as things happen in it: soft notes
//! over a low breath of wind, for the tree the app grows.
//!
//! These are not [`Tone`](super::Tone)s. Nobody picks them, they are far
//! quieter than an alarm, and each keeps the level it is written at so that a
//! step stays softer than a finished day.

use std::f32::consts::TAU;

use super::synth::{attack, fade_tail, to_stereo};
use super::{Pcm, SAMPLE_RATE};
use crate::motion::Cue;

/// The level of the whole set.
const LEVEL: f32 = 0.9;

/// When the second note of a tick comes: as its leaf lands on the tree.
const LANDING: f32 = 0.62;

/// The longest any of them lasts, in seconds.
const LONGEST: f32 = 3.4;

/// Silence below this is cut from the end.
const INAUDIBLE: f32 = 0.0006;

struct Score {
	buffer: Vec<f32>,
}

impl Score {
	fn new() -> Self {
		Self {
			buffer: vec![0.0; (LONGEST * SAMPLE_RATE as f32) as usize],
		}
	}

	/// One decaying sine.
	fn partial(&mut self, frequency: f32, amplitude: f32, decay: f32, start: f32) {
		let from = (start * SAMPLE_RATE as f32) as usize;
		for (index, sample) in self.buffer.iter_mut().skip(from).enumerate() {
			let t = index as f32 / SAMPLE_RATE as f32;
			*sample +=
				amplitude * attack(t, 0.004) * (-decay * t).exp() * (TAU * frequency * t).sin();
		}
	}

	/// A soft, round pluck.
	fn note(&mut self, frequency: f32, start: f32, amplitude: f32) {
		self.partial(frequency, amplitude, 4.6, start);
		self.partial(frequency * 2.0, amplitude * 0.13, 8.0, start);
		self.partial(frequency * 3.0, amplitude * 0.035, 13.0, start);
	}

	/// Notes one after another.
	fn run(&mut self, frequencies: &[f32], gap: f32, start: f32, amplitude: f32) {
		for (index, &frequency) in frequencies.iter().enumerate() {
			self.note(frequency, start + gap * index as f32, amplitude);
		}
	}

	/// Noise with everything above a falling or rising cutoff taken out,
	/// swelling over its first quarter and dying away over the rest.
	fn wind(&mut self, start: f32, amplitude: f32, length: f32, from: f32, to: f32) {
		let first = (start * SAMPLE_RATE as f32) as usize;
		let frames = (length * SAMPLE_RATE as f32) as usize;
		let mut seed = 0x2545_F491_u32;
		let (mut x1, mut x2, mut y1, mut y2) = (0.0_f32, 0.0, 0.0, 0.0);
		for (index, sample) in self.buffer.iter_mut().skip(first).take(frames).enumerate() {
			seed ^= seed << 13;
			seed ^= seed >> 17;
			seed ^= seed << 5;
			let white = seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
			let share = index as f32 / frames as f32;
			// A second-order low-pass filter with next to no resonance.
			let cutoff = from * (to / from).powf(share);
			let (sin, cos) = (TAU * cutoff / SAMPLE_RATE as f32).sin_cos();
			let alpha = sin / (2.0 * 1.05);
			let a0 = 1.0 + alpha;
			let feed = (1.0 - cos) / 2.0 / a0;
			let filtered =
				feed * (white + 2.0 * x1 + x2) + 2.0 * cos / a0 * y1 - (1.0 - alpha) / a0 * y2;
			(x2, x1, y2, y1) = (x1, white, y1, filtered);
			let envelope = if share < 0.25 {
				share / 0.25
			} else {
				(1.0 - share) / 0.75
			};
			*sample += amplitude * envelope * filtered;
		}
	}

	/// One low, slow breath.
	fn breeze(&mut self, start: f32, amplitude: f32, length: f32) {
		self.wind(start, amplitude, length, 520.0, 300.0);
		self.wind(
			start + length * 0.12,
			amplitude * 0.45,
			length * 0.8,
			760.0,
			420.0,
		);
	}

	fn finish(mut self) -> Pcm {
		for sample in &mut self.buffer {
			*sample *= LEVEL;
		}
		let end = self
			.buffer
			.iter()
			.rposition(|sample| sample.abs() > INAUDIBLE)
			.map_or(0, |last| last + 1);
		self.buffer.truncate(end);
		fade_tail(&mut self.buffer, 0.03);
		to_stereo(self.buffer)
	}
}

/// The sound of a moment, or `None` for one that is silent.
pub fn render(cue: Cue) -> Option<Pcm> {
	let mut score = Score::new();
	let s = &mut score;
	match cue {
		Cue::Open => s.breeze(0.0, 0.05, 0.3),
		Cue::Step => {
			s.breeze(0.0, 0.07, 0.35);
			s.note(440.0, 0.0, 0.045);
		}
		Cue::Add => {
			s.breeze(0.0, 0.05, 0.25);
			s.note(392.0, 0.02, 0.08);
		}
		Cue::Tick => {
			s.breeze(0.0, 0.08, 0.35);
			s.note(659.3, 0.03, 0.12);
			s.note(880.0, LANDING, 0.1);
		}
		Cue::Undo => {
			s.breeze(0.0, 0.06, 0.35);
			s.note(329.6, 0.0, 0.075);
		}
		Cue::Lift => {
			s.breeze(0.0, 0.05, 0.2);
			s.note(293.7, 0.0, 0.045);
		}
		Cue::Drop | Cue::Arrange => {
			s.partial(130.8, 0.16, 16.0, 0.0);
			s.note(261.6, 0.015, 0.1);
			s.breeze(0.02, 0.06, 0.25);
		}
		Cue::Habit => {
			s.breeze(0.04, 0.07, 0.35);
			s.note(587.3, 0.0, 0.12);
			s.note(880.0, LANDING, 0.09);
		}
		Cue::Streak => {
			s.breeze(0.0, 0.07, 0.9);
			s.run(&[392.0, 494.0, 587.3, 659.3, 784.0], 0.11, 0.0, 0.11);
		}
		Cue::Start => {
			s.partial(196.0, 0.12, 12.0, 0.0);
			s.note(440.0, 0.07, 0.11);
			s.breeze(0.08, 0.06, 0.4);
		}
		Cue::Break => {
			s.breeze(0.0, 0.1, 1.2);
			s.run(&[659.3, 523.3], 0.2, 0.1, 0.11);
		}
		Cue::AllDone => {
			s.breeze(0.0, 0.09, 1.4);
			s.run(
				&[392.0, 494.0, 587.3, 784.0, 988.0, 1174.7],
				0.11,
				0.05,
				0.11,
			);
		}
		Cue::Goal => {
			s.breeze(0.0, 0.08, 1.0);
			s.run(&[440.0, 554.4, 659.3, 880.0], 0.12, 0.0, 0.13);
		}
		Cue::Shutdown => {
			s.breeze(0.0, 0.09, 1.9);
			s.run(&[587.3, 494.0, 392.0, 293.7], 0.32, 0.15, 0.1);
		}
		// A stopwatch has a click, not a breeze.
		Cue::TimerStart => {
			s.partial(196.0, 0.12, 12.0, 0.0);
			s.note(440.0, 0.07, 0.09);
		}
		Cue::TimerEnd => return None,
	}
	Some(score.finish())
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::sounds::CHANNELS;

	fn sounds() -> impl Iterator<Item = (Cue, Pcm)> {
		Cue::ALL
			.into_iter()
			.filter_map(|cue| Some((cue, render(cue)?)))
	}

	fn peak(pcm: &Pcm) -> f32 {
		pcm.iter()
			.fold(0.0_f32, |peak, sample| peak.max(sample.abs()))
	}

	#[test]
	fn each_is_quieter_than_an_alarm_but_not_silent() {
		for (cue, pcm) in sounds() {
			let peak = peak(&pcm);
			assert!((0.005..0.45).contains(&peak), "{cue:?} {peak}");
			let seconds = pcm.len() as f32 / CHANNELS as f32 / SAMPLE_RATE as f32;
			assert!((0.15..LONGEST).contains(&seconds), "{cue:?} {seconds}");
		}
	}

	#[test]
	fn each_starts_and_ends_at_silence() {
		for (cue, pcm) in sounds() {
			assert_eq!(pcm[0], 0.0, "{cue:?}");
			assert!(pcm[pcm.len() - 1].abs() < 1e-3, "{cue:?}");
		}
	}

	/// The first version hissed: about an eighth of a tick lay above 2.5 kHz.
	#[test]
	fn none_of_them_is_scratchy() {
		for (cue, pcm) in sounds() {
			// What two one-pole high-passes at 2.5 kHz let through.
			let keep = (-TAU * 2500.0 / SAMPLE_RATE as f32).exp();
			let mut low = [0.0_f32; 2];
			let (mut high, mut total) = (0.0_f32, 0.0_f32);
			for sample in pcm.iter().step_by(CHANNELS) {
				let mut above = *sample;
				for low in &mut low {
					*low = *low * keep + above * (1.0 - keep);
					above -= *low;
				}
				high += above * above;
				total += sample * sample;
			}
			assert!(high / total < 0.04, "{cue:?} {}", high / total);
		}
	}
}
