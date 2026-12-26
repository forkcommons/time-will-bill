#!/usr/bin/env bash
# Check the signature on SHA256SUMS, then check every release file with it.
#
# Usage:
#   packaging/verify-release.sh <allowed-signers-file> <identity> [directory]
#
# The directory defaults to packaging/dist.
# allowed-signers-file has one line: <identity> ssh-ed25519 AAAA...
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
ALLOWED="${1:-}"
IDENTITY="${2:-}"
DIR="${3:-$SCRIPT_DIR/dist}"

if [ -z "$ALLOWED" ] || [ -z "$IDENTITY" ] || [ "$ALLOWED" = "-h" ] || [ "$ALLOWED" = "--help" ]; then
  echo "Usage: packaging/verify-release.sh <allowed-signers-file> <identity> [directory]" >&2
  exit 2
fi
[ -f "$ALLOWED" ] || { echo "allowed-signers file not found: $ALLOWED" >&2; exit 1; }
[ -f "$DIR/SHA256SUMS" ] || { echo "SHA256SUMS not found in $DIR" >&2; exit 1; }
[ -f "$DIR/SHA256SUMS.sig" ] || { echo "SHA256SUMS.sig not found in $DIR" >&2; exit 1; }
command -v ssh-keygen >/dev/null 2>&1 || { echo "ssh-keygen is required." >&2; exit 1; }

if command -v sha256sum >/dev/null 2>&1; then
  sha_cmd=(sha256sum)
elif command -v shasum >/dev/null 2>&1; then
  sha_cmd=(shasum -a 256)
else
  echo "sha256sum or shasum is required." >&2
  exit 1
fi

ssh-keygen -Y verify -f "$ALLOWED" -I "$IDENTITY" -n file -s "$DIR/SHA256SUMS.sig" < "$DIR/SHA256SUMS"

cd -- "$DIR"
"${sha_cmd[@]}" -c SHA256SUMS
echo "Signature and all checksums are good."
