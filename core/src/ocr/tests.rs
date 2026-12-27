//! Reads a drawn label with the real models. Not part of the usual run, for it
//! needs them and ONNX Runtime:
//!
//! ```sh
//! scripts/fetch-ocr-models.sh
//! ORT_DYLIB_PATH=/path/to/libonnxruntime.so cargo test -p zenosyne-core ocr -- --ignored
//! ```

use super::*;
use crate::food::picture;

#[test]
#[ignore = "needs ONNX Runtime and the models of scripts/fetch-ocr-models.sh"]
fn a_label_in_a_photo_becomes_a_food() {
	let file = |name: &str| {
		let directory = concat!(env!("CARGO_MANIFEST_DIR"), "/../target/ocr-models");
		std::fs::read(format!("{directory}/{name}")).unwrap()
	};
	let models = Models {
		detect: &file("PP-OCRv6_det_small.onnx"),
		turn: &file("ch_ppocr_mobile_v2.0_cls_mobile.onnx"),
		recognize: &file("PP-OCRv6_rec_small.onnx"),
	};
	let photo = include_bytes!("../../tests/images/label.jpg");
	let upright = image::load_from_memory(photo).unwrap();
	// However the phone was held.
	for picture in [upright.clone(), upright.rotate180(), upright.rotate90()] {
		let mut bytes = std::io::Cursor::new(Vec::new());
		picture
			.write_to(&mut bytes, image::ImageFormat::Png)
			.unwrap();
		let food = picture::read_label(&bytes.into_inner(), models)
			.unwrap()
			.expect("nutrition facts");
		assert_eq!(food.serving, Some(25.0));
		let values = food.per_100;
		assert_eq!(values.kcal, Some(456.0));
		assert_eq!(values.fat, Some(16.0));
		assert_eq!(values.saturated_fat, Some(1.8));
		assert_eq!(values.carbs, Some(66.0));
		assert_eq!(values.sugars, Some(21.0));
		assert_eq!(values.protein, Some(8.2));
		assert_eq!(values.sodium, Some(300.0));
	}
}
