#!/usr/bin/env bash
# Make SHA256SUMS for the release files and sign it with an SSH signing key.
#
# Usage:
#   packaging/sign-release.sh <ssh-private-key> [directory]
#
# The directory defaults to packaging/dist. Every regular file in it is listed
# in SHA256SUMS, except SHA256SUMS and SHA256SUMS.sig. The private key is used
# only by ssh-keygen. This script never prints it and never copies it.
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
KEY="${1:-}"
DIR="${2:-$SCRIPT_DIR/dist}"

if [ -z "$KEY" ] || [ "$KEY" = "-h" ] || [ "$KEY" = "--help" ]; then
  echo "Usage: packaging/sign-release.sh <ssh-private-key> [directory]" >&2
  exit 2
fi
[ -f "$KEY" ] || { echo "Private key file not found: $KEY" >&2; exit 1; }
[ -d "$DIR" ] || { echo "Directory not found: $DIR" >&2; exit 1; }
command -v ssh-keygen >/dev/null 2>&1 || { echo "ssh-keygen is required." >&2; exit 1; }

if command -v sha256sum >/dev/null 2>&1; then
  sha_cmd=(sha256sum)
elif command -v shasum >/dev/null 2>&1; then
  sha_cmd=(shasum -a 256)
else
  echo "sha256sum or shasum is required." >&2
  exit 1
fi

cd -- "$DIR"
rm -f SHA256SUMS SHA256SUMS.sig

files=()
while IFS= read -r name; do
  case "$name" in
    ""|SHA256SUMS|SHA256SUMS.sig|*.sig) ;;
    *) files+=("$name") ;;
  esac
done < <(LC_ALL=C find . -maxdepth 1 -type f -print | LC_ALL=C sed 's|^\./||' | LC_ALL=C sort)

if [ "${#files[@]}" -eq 0 ]; then
  echo "No release files found in $DIR." >&2
  exit 1
fi

for name in "${files[@]}"; do
  "${sha_cmd[@]}" "$name"
done > SHA256SUMS

ssh-keygen -Y sign -f "$KEY" -n file SHA256SUMS >/dev/null
[ -f SHA256SUMS.sig ] || { echo "ssh-keygen did not write SHA256SUMS.sig." >&2; exit 1; }

echo "Wrote $DIR/SHA256SUMS"
echo "Wrote $DIR/SHA256SUMS.sig"
cat SHA256SUMS
