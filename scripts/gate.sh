#!/usr/bin/env bash
# البوابة: يشغّلها الوكيل قبل كل تسليم، وتشغّلها CI. لا تعدّلها.
set -euo pipefail
cd "$(dirname "$0")/.."
sha256sum --check --quiet PROTECTED.sha256
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --lib --bins --locked
# اختبارات القبول للمهام المنجزة: سطر لكل مهمة "crate test_file"
while read -r crate test; do
  [[ -z "${crate:-}" || "$crate" == \#* ]] && continue
  cargo test -p "$crate" --test "$test" --locked
done < scripts/done.txt
echo "GATE PASSED"
