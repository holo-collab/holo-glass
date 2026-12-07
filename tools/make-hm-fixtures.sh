#!/usr/bin/env bash
# Draws every kit sample with Holo Manga's own functions, in a throwaway plain copy of Holo Manga at
# cdd0338 made OUTSIDE its repository, and writes the pictures and instance lists to fixtures/hm.
# Nothing is written to Holo Manga's repository; the script checks that at the end.
set -euo pipefail
KIT="$(cd "$(dirname "$0")/.." && pwd)"
HM=/home/debian/manga-reader-rs
W=/home/debian/holo-glass-work/hm-cdd0338
source "$HOME/.cargo/env"

status_before="$(git -C "$HM" status --porcelain)"
head_before="$(git -C "$HM" rev-parse HEAD)"

# 1. A plain copy: no git link, nothing written to Holo Manga's repository.
rm -rf "$W"
mkdir -p "$W"
git -C "$HM" archive cdd0338 | tar -x -C "$W"

# 2. The kit's portable sample files and the exporter go into the copy.
cp "$KIT/crates/glass/src/samples/values.rs" "$W/crates/ui/src/kit_values.rs"
sed 's/holo_glass_draw/manga_draw/g' "$KIT/crates/glass/src/samples/page.rs" > "$W/crates/ui/src/kit_page.rs"
cp "$KIT/tools/hm-fixtures/kit_fixtures.rs" "$W/crates/ui/src/kit_fixtures.rs"

# 3. In the copy only: the three modules under draw_ui (so the exporter sees its private functions)
#    and the png writer for the tests.
cat >> "$W/crates/ui/src/draw_ui.rs" <<'RS'

#[cfg(all(test, feature = "wgpu"))]
#[path = "kit_values.rs"]
mod kit_values;
#[cfg(all(test, feature = "wgpu"))]
#[path = "kit_page.rs"]
mod kit_page;
#[cfg(all(test, feature = "wgpu"))]
#[path = "kit_fixtures.rs"]
mod kit_fixtures;
RS
printf '\nimage = { version = "0.25", default-features = false, features = ["png"] }\n' >> "$W/crates/ui/Cargo.toml"
# The exporter needs these two private functions of the copy.
sed -i 's/^fn draw_row_cards_at(/pub(crate) fn draw_row_cards_at(/' "$W/crates/ui/src/draw_ui.rs"

# 4. Build and run in the copy, with its build folder under the scratch area.
mkdir -p "$KIT/fixtures/hm"
CARGO_TARGET_DIR=/home/debian/holo-glass-work/hm-target \
HG_FIXTURE_OUT="$KIT/fixtures/hm" HG_OWN_OUT=/home/debian/holo-glass-work/hm-own \
VK_DRIVER_FILES=/usr/share/vulkan/icd.d/radeon_icd.json \
  timeout 1800 cargo test --manifest-path "$W/Cargo.toml" -p manga-ui --features wgpu kit_fixtures -- --nocapture

# 5. Holo Manga's own repository must be exactly as it was.
status_after="$(git -C "$HM" status --porcelain)"
head_after="$(git -C "$HM" rev-parse HEAD)"
echo "HM status: $status_after"
echo "HM head:   $head_after"
if [ "$status_before" != "$status_after" ] || [ "$head_before" != "$head_after" ]; then
  echo "FAIL: Holo Manga's repository changed" >&2
  exit 1
fi
echo "Holo Manga's repository is unchanged."
