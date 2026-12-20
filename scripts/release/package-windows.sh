#!/usr/bin/env sh
# SPDX-License-Identifier: CPAL-1.0
# Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
# Builds the update ZIP of a Windows build (docs/specs/UPDATES.md):
#   scripts/release/package-windows.sh <folder with boothsoft.exe> <out.zip>
# Contents: the executables, the bundled theme, LICENSE and NOTICE. Never a
# manufacturer's kit library: those stay on the booth untouched.
set -eu
bin="$1"; out="$(cd "$(dirname "$2")" && pwd)/$(basename "$2")"
root="$(cd "$(dirname "$0")/../.." && pwd)"
stage="$(mktemp -d)"
for exe in boothsoft.exe boothsoft-guard.exe boothsoft-doctor.exe; do
  [ -f "$bin/$exe" ] && cp "$bin/$exe" "$stage/"
done
[ -f "$stage/boothsoft.exe" ] || { echo "no boothsoft.exe in $bin" >&2; exit 1; }
mkdir -p "$stage/themes" && cp -R "$root/themes/default" "$root/themes/noel" "$stage/themes/"
cp "$root/LICENSE" "$root/NOTICE" "$stage/"
rm -f "$out"; (cd "$stage" && zip -qr -9 "$out" .)
rm -rf "$stage"
ls -l "$out"
