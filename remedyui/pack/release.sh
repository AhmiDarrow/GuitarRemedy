#!/usr/bin/env bash
# The release workflow's steps (.github/workflows/release-sign.yml), runnable anywhere with bash:
#
#   release.sh sign <folder>          signs every package in <folder> (<file>.sig, minisign text)
#                                     with TAURI_SIGNING_PRIVATE_KEY, the update key as Tauri
#                                     stores it; TAURI names the tauri CLI program
#   release.sh gather <folder> <out>  latest.json, the checks of both updaters (SIGCHECK names
#                                     the sigcheck program) and SHA256SUMS, all into <out>
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)

case "${1:-}" in
sign)
  dist=$2
  : "${TAURI:?the tauri CLI program}" "${TAURI_SIGNING_PRIVATE_KEY:?the update key}"
  rm -f "$dist"/*.sig "$dist"/latest.json "$dist"/SHA256SUMS
  for f in "$dist"/*; do
    # The key was made with an empty password; --password= says so without a prompt.
    "$TAURI" signer sign --password= "$f" >/dev/null
    # Tauri writes the base64 of the signature text; the release carries the text itself, as
    # cargo remedy writes it (latest.json then holds its base64, which Tauri reads).
    if ! head -c 18 "$f.sig" | grep -q '^untrusted comment:'; then
      base64 -d "$f.sig" > "$f.sig.text"
      mv "$f.sig.text" "$f.sig"
    fi
    echo "signed $(basename "$f")"
  done
  ;;
gather)
  dist=$2 out=$3
  : "${SIGCHECK:?the sigcheck program}"
  "${PYTHON:-python3}" "$here/latest_json.py" --dist "$dist" --out "$out"
  "$SIGCHECK" "$root/src-tauri/tauri.conf.json" "$out/latest.json" "$out"
  (cd "$out" && rm -f SHA256SUMS && sha256sum -- * > SHA256SUMS.tmp && mv SHA256SUMS.tmp SHA256SUMS)
  ;;
*)
  sed -n '2,9p' "$0" >&2
  exit 2
  ;;
esac
