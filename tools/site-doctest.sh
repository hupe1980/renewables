#!/usr/bin/env bash
# Compiles and runs every Rust example on the site against the crate.
# Zola hides setup lines through `rust,hide_lines=…`, an attribute rustdoc does not know
# and would skip; it is stripped here so rustdoc runs every block. First, every `# ` setup
# line must be listed in hide_lines, or the site would show it.
set -euo pipefail
bad=0
for f in site/content/docs/*.md site/includes/*.md; do
    awk -v file="$f" '
        /^```rust/ { inblock = 1; start = NR; n = 0; want = ""; have = ""
                     if (match($0, /hide_lines=[0-9 ]+/)) have = " " substr($0, RSTART + 11, RLENGTH - 11) " "
                     gsub(/ +/, " ", have); next }
        inblock && /^```/ { inblock = 0; if (want " " != (have == "" ? " " : have)) {
                     printf "%s:%d: hide_lines=%s but the hidden lines are%s\n", file, start, have, want; bad = 1 }; next }
        inblock { n++; if ($0 == "#" || $0 ~ /^# /) want = want " " n }
        END { exit bad }' "$f" || bad=1
done
[ "$bad" -eq 0 ] || exit 1
cargo build --quiet --locked --lib
out=target/site-doctest
mkdir -p "$out"
for f in site/content/docs/*.md; do
    page="$out/$(basename "$f")"
    sed -E 's/^```rust,hide_lines=.*$/```rust/' "$f" > "$page"
    rustdoc --edition 2024 --test "$page" \
        --extern renewables=target/debug/librenewables.rlib -L target/debug/deps
done
