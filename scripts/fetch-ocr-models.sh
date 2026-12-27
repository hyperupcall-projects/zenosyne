#!/bin/sh
# Get the models that read nutrition facts in photos (see core/src/ocr).
#
# They are PP-OCRv6 by PaddleOCR (Baidu), as RapidOCR converts and publishes
# them in its Python package. Both are Apache-2.0. The files go to
# target/ocr-models, where dioxus/build.rs puts them into the app. They are
# 31 MB, so they are not in the repository.
#
# Usage: scripts/fetch-ocr-models.sh

set -eu

repo_root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
models=$repo_root/target/ocr-models
wheel_url=https://files.pythonhosted.org/packages/95/6b/9867b4316ef83931a631470c9a79145a4f1206866085363b012b7bf58c75/rapidocr-3.10.1-py3-none-any.whl
wheel_sum=2ee479ab844a802aaffb22b8dd3ae05b5a5f73094578cfdd533c16bf8431a31d

fail() {
    echo "fetch-ocr-models.sh: $*" >&2
    exit 1
}

sum_of() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d' ' -f1
    else
        shasum -a 256 "$1" | cut -d' ' -f1
    fi
}

check() {
    (cd "$1" && while read -r sum name; do
        [ -f "$name" ] && [ "$(sum_of "$name")" = "$sum" ] || exit 1
    done) <<SUMS
090f04abcd9d9a7498bc4ebf677e4cb9bdce1fe4197ddb7e529f1ef44e1ff94f PP-OCRv6_det_small.onnx
6f327246b50388f3c176ae304bd95767ea6dc0c9ae92153ef8cbe210b3c14884 PP-OCRv6_rec_small.onnx
e47acedf663230f8863ff1ab0e64dd2d82b838fceb5957146dab185a89d6215c ch_ppocr_mobile_v2.0_cls_mobile.onnx
SUMS
}

if [ -d "$models" ] && check "$models"; then
    echo "OCR models: already in $models"
    exit 0
fi
for tool in curl unzip; do
    command -v "$tool" >/dev/null 2>&1 || fail "$tool is needed"
done
mkdir -p "$repo_root/target"
work=$(mktemp -d "$repo_root/target/ocr-models.XXXXXX")
trap 'rm -rf "$work"' EXIT
curl --fail --location --silent --show-error --retry 3 --output "$work/rapidocr.whl" "$wheel_url" ||
    fail "could not download RapidOCR's models"
[ "$(sum_of "$work/rapidocr.whl")" = "$wheel_sum" ] || fail "the download is not the expected file"
mkdir "$work/models"
unzip -q -j "$work/rapidocr.whl" \
    rapidocr/models/PP-OCRv6_det_small.onnx \
    rapidocr/models/PP-OCRv6_rec_small.onnx \
    rapidocr/models/ch_ppocr_mobile_v2.0_cls_mobile.onnx \
    -d "$work/models"
check "$work/models" || fail "the models are not the expected files"
mkdir -p "$models"
mv -f "$work"/models/*.onnx "$models/"
echo "OCR models: $models"
