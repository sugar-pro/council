#!/usr/bin/env bash
# تشغيل المجلس على هذا الجهاز: bash scripts/run.sh
set -euo pipefail
cd "$(dirname "$0")/.."
if [ ! -f council.toml ]; then
  cp council.example.toml council.toml
  echo "أنشأتُ council.toml من المثال. ضع فيه أسماء النماذج وأسعارها من مزوّدك، ثم أعد التشغيل."
  exit 0
fi
if [ -z "${COUNCIL_API_KEY:-}" ]; then
  read -rsp "ألصق مفتاح API (لن يظهر ولن يُحفظ)، ثم Enter: " COUNCIL_API_KEY
  echo
  export COUNCIL_API_KEY
fi
exec cargo run --release --locked -p council-app -- serve
