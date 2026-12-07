//! The 24-unit stopwatch used by the clock button on both platforms.
pub const CENTER: [f32; 2] = [12.0, 14.0];
pub const FACE_RADIUS: f32 = 8.6;
pub const CROWN: [f32; 4] = [9.3, 1.2, 5.4, 2.6];
pub const CROWN_RADIUS: f32 = 1.1;
pub const NECK: [f32; 4] = [11.15, 3.4, 1.7, 2.4];
pub const SHOULDER: [[f32; 2]; 2] = [[17.9, 5.5], [19.6, 3.8]];
pub const TICKS: [[[f32; 2]; 2]; 4] = [
	[[12.0, 7.0], [12.0, 8.3]],
	[[19.0, 14.0], [17.7, 14.0]],
	[[12.0, 21.0], [12.0, 19.7]],
	[[5.0, 14.0], [6.3, 14.0]],
];

pub fn sweep_points(sweep: Option<f32>) -> Option<impl Iterator<Item = [f32; 2]>> {
	let share = sweep.unwrap_or(0.2).clamp(0.0, 1.0);
	let steps = (share * 60.0).ceil().max(2.0) as usize;
	(share > 0.005).then(|| {
		(0..=steps).map(move |step| {
			let angle = std::f32::consts::TAU * share * step as f32 / steps as f32;
			let (sin, cos) = angle.sin_cos();
			[CENTER[0] + 6.4 * sin, CENTER[1] - 6.4 * cos]
		})
	})
}
