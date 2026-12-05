#!/usr/bin/env sh
# SPDX-License-Identifier: CPAL-1.0
# Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
# Publishes a signed release for the one-button update (docs/specs/UPDATES.md).
#   BOOTHSOFT_SIGNING_KEY=key.pem GITHUB_TOKEN=… scripts/release/publish.sh 0.18.0 a.zip [b.zip…]
# Each ZIP gets <zip>.sig (Ed25519, hex). The release is created as v<version> on
# $BOOTHSOFT_REPO (default Ryvexam/BoothSoft) with the CHANGELOG section as notes.
set -eu
version="$1"; shift
repo="${BOOTHSOFT_REPO:-Ryvexam/BoothSoft}"
key="${BOOTHSOFT_SIGNING_KEY:?path to the Ed25519 private key}"
: "${GITHUB_TOKEN:?GitHub token with contents:write}"
api="https://api.github.com/repos/$repo"
auth="Authorization: Bearer $GITHUB_TOKEN"

for zip in "$@"; do
  openssl pkeyutl -sign -rawin -inkey "$key" -in "$zip" | od -An -v -tx1 | tr -d ' \n' > "$zip.sig"
done

notes=$(awk -v v="$version" '$0 ~ "^## \\[" v "\\]" {on=1; next} on && /^## \[/ {exit} on' CHANGELOG.md)
body=$(python3 -c 'import json,sys; print(json.dumps({"tag_name": "v"+sys.argv[1], "name": "BoothSoft "+sys.argv[1], "body": sys.argv[2]}))' "$version" "$notes")
id=$(curl -fsS -H "$auth" -H "Accept: application/vnd.github+json" -d "$body" "$api/releases" \
  | python3 -c 'import json,sys; print(json.load(sys.stdin)["id"])')

for zip in "$@"; do
  for file in "$zip" "$zip.sig"; do
    curl -fsS -H "$auth" -H "Content-Type: application/octet-stream" --data-binary "@$file" \
      "https://uploads.github.com/repos/$repo/releases/$id/assets?name=$(basename "$file")" > /dev/null
    echo "uploaded $(basename "$file")"
  done
done
echo "https://github.com/$repo/releases/tag/v$version"
