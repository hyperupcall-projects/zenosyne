//! Puts the models that read nutrition facts into the app. They are too large
//! for the repository, so `scripts/fetch-ocr-models.sh` gets them first. The
//! Android app is not built without them; elsewhere it then says that it cannot
//! read nutrition facts.

use std::path::{Path, PathBuf};
use std::{env, fs};

const MODELS: [(&str, &str); 3] = [
	("detect", "PP-OCRv6_det_small.onnx"),
	("turn", "ch_ppocr_mobile_v2.0_cls_mobile.onnx"),
	("recognize", "PP-OCRv6_rec_small.onnx"),
];

fn main() {
	let directory =
		Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../target/ocr-models");
	println!("cargo::rerun-if-changed=build.rs");
	let files: Vec<PathBuf> = MODELS
		.iter()
		.map(|(_, file)| directory.join(file))
		.collect();
	for file in &files {
		// One that is not there yet counts as changed, which costs little.
		println!("cargo::rerun-if-changed={}", file.display());
	}
	let value = if files.iter().all(|file| file.is_file()) {
		let fields: String = MODELS
			.iter()
			.zip(&files)
			.map(|((field, _), file)| {
				let file = file.canonicalize().unwrap();
				format!("{field}: include_bytes!({:?}), ", file.to_str().unwrap())
			})
			.collect();
		format!("Some(zenosyne_core::ocr::Models {{ {fields} }})")
	} else {
		assert!(
			env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("android"),
			"the OCR models are missing: run scripts/fetch-ocr-models.sh"
		);
		"None".to_owned()
	};
	let output = Path::new(&env::var("OUT_DIR").unwrap()).join("ocr_models.rs");
	fs::write(output, value).unwrap();
}
