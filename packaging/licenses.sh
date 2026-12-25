#!/usr/bin/env bash
# Writes THIRD_PARTY_LICENSES.txt. Needs `cargo install cargo-about --locked --features cli`.
set -euo pipefail
cd "$(dirname "$0")/.."

list=THIRD_PARTY_LICENSES.txt
new_list=$(mktemp)
trap 'rm -f "$new_list"' EXIT
cargo about generate --locked --all-features -c packaging/about.toml packaging/about.hbs > "$new_list"

# cargo-about recognizes these licences, but leaves out who holds the copyrights of the C code.
manifest=$(cargo metadata --locked --format-version 1 | grep -o '"[^"]*/aws-lc-sys-[^"/]*/Cargo.toml"' | head -1 | tr -d '"')
{
    printf '\n%080d\n' 0 | tr 0 =
    printf 'Notices of AWS-LC, the C library in aws-lc-sys\n\n'
    cat "$(dirname "$manifest")/aws-lc/LICENSE"
} >> "$new_list"
cp "$new_list" "$list"
