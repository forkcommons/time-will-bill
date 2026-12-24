#!/usr/bin/env bash
set -euo pipefail

DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
CALLER_PWD="$PWD"
ENV_FILE="$DIR/.env"
MARKER_FILE="$DIR/.env.setup-complete"

usage() {
    cat <<'EOF'
Restore a Time and Billing backup on this machine or a new machine.

Usage:
  ./restore.sh [--yes] <backup-file.tar.gz>

The backup contains the database, uploaded files, app data, and .env.
Restore stops the server first and asks before replacing data.
Use --yes for automation.
EOF
}

die() {
    printf '%s\n' "$*" >&2
    exit 1
}

require_docker() {
    if ! command -v docker >/dev/null 2>&1; then
        printf '%s\n' "Docker is not installed. Install Docker Engine first, then try again." >&2
        exit 1
    fi
    local compose_version
    compose_version="$(docker compose version --short 2>/dev/null || true)"
    if [[ ! "$compose_version" =~ ^v?([2-9]|[1-9][0-9]+)\. ]]; then
        printf '%s\n' "Docker Compose v2 is not available. Install the Docker Compose plugin, then try again." >&2
        exit 1
    fi
}

read_env_value() {
    local key="$1"
    local file="${2:-$ENV_FILE}"
    local line value
    line="$(grep -m1 -E "^${key}=" "$file" 2>/dev/null || true)"
    if [[ -z "$line" ]]; then
        return 1
    fi
    value="${line#*=}"
    if [[ ${#value} -ge 2 ]]; then
        if [[ "${value:0:1}" == '"' && "${value: -1}" == '"' ]]; then
            value="${value:1:${#value}-2}"
        elif [[ "${value:0:1}" == "'" && "${value: -1}" == "'" ]]; then
            value="${value:1:${#value}-2}"
        fi
    fi
    printf '%s' "$value"
}

resolve_file() {
    local path="$1"
    if [[ "$path" != /* ]]; then
        path="$CALLER_PWD/$path"
    fi
    printf '%s' "$path"
}

fail_restore() {
    printf '\nRestore failed at: %s\n' "$1" >&2
    printf '%s\n' "Check the logs with: docker compose logs app db" >&2
    exit 1
}

ASSUME_YES=0
ARCHIVE=""

while [[ $# -gt 0 ]]; do
    case "$1" in
        -h|--help)
            usage
            exit 0
            ;;
        --yes|-y)
            ASSUME_YES=1
            shift
            ;;
        -*)
            die "Unknown option: $1. Run ./restore.sh --help for help."
            ;;
        *)
            if [[ -n "$ARCHIVE" ]]; then
                die "Use one backup file at a time."
            fi
            ARCHIVE="$1"
            shift
            ;;
    esac
done

[[ -n "$ARCHIVE" ]] || die "Usage: ./restore.sh [--yes] <backup-file.tar.gz>"
ARCHIVE="$(resolve_file "$ARCHIVE")"
[[ -f "$ARCHIVE" && -r "$ARCHIVE" ]] || die "Cannot read backup file: $ARCHIVE"

require_docker
cd "$DIR"

tmp="$(mktemp -d)" || die "Could not create a temporary folder."
chmod 700 "$tmp"
cleanup() {
    if [[ -n "${tmp:-}" && -d "$tmp" ]]; then
        rm -rf -- "$tmp"
    fi
}
trap cleanup EXIT

if ! tar -tzf "$ARCHIVE" > "$tmp/files.txt" 2>/dev/null; then
    die "The backup file is not a valid tar.gz file."
fi

if grep -Eq '(^/|(^|/)\.\.(/|$))' "$tmp/files.txt"; then
    die "The backup file contains unsafe paths."
fi

for name in .env pg_dump.custom app_data.tar app_files.tar app_static_uploads.tar; do
    if ! grep -qxE "(\./)?${name}" "$tmp/files.txt"; then
        die "The backup file is missing $name."
    fi
done

if ! tar -xzf "$ARCHIVE" -C "$tmp" --no-same-owner; then
    die "Could not unpack the backup file."
fi
chmod 600 "$tmp/.env"

for key in POSTGRES_DB POSTGRES_USER POSTGRES_PASSWORD SECRET_KEY SETTINGS_ENCRYPTION_KEY SITE_ADDRESS TZ CURRENCY; do
    if ! value="$(read_env_value "$key" "$tmp/.env" 2>/dev/null)" || [[ -z "$value" ]]; then
        die "The backup .env is missing $key."
    fi
done

RESTORED_MODE="$(read_env_value COMPOSE_PROFILES "$tmp/.env" || true)"
if [[ "$RESTORED_MODE" != "public" && "$RESTORED_MODE" != "tunnel" ]]; then
    tunnel_token="$(read_env_value TUNNEL_TOKEN "$tmp/.env" || true)"
    if [[ -n "$tunnel_token" ]]; then
        RESTORED_MODE="tunnel"
    else
        RESTORED_MODE="public"
    fi
fi
RESTORED_SITE="$(read_env_value SITE_ADDRESS "$tmp/.env" || true)"

if [[ "$ASSUME_YES" -ne 1 ]]; then
    if [[ ! -t 0 ]]; then
        die "Restore will replace data. Run again with --yes to confirm."
    fi
    printf '%s\n' "This will stop the server and replace its database, files, and .env."
    read -r -p "Continue? Type yes: " answer
    answer="$(printf '%s' "$answer" | tr '[:upper:]' '[:lower:]')"
    if [[ "$answer" != "yes" && "$answer" != "y" ]]; then
        die "Restore cancelled."
    fi
fi

if [[ -f "$ENV_FILE" ]]; then
    printf '%s\n' "==> Stopping the server"
    if ! docker compose --profile public --profile tunnel stop; then
        die "Could not stop the server. Nothing was replaced."
    fi
fi

printf '%s\n' "==> Building the app image"
if ! docker compose --env-file "$tmp/.env" --profile "$RESTORED_MODE" build app; then
    die "Could not build the app image. The existing .env and data were not changed."
fi

printf '%s\n' "==> Restoring settings"
if ! (
    umask 077
    cp -- "$tmp/.env" "$ENV_FILE"
    chmod 600 "$ENV_FILE"
); then
    die "Could not replace .env. Check that the folder is writable."
fi

printf '%s\n' "==> Starting the database"
if ! docker compose --profile "$RESTORED_MODE" up -d --wait db; then
    fail_restore "Start the database"
fi

printf '%s\n' "==> Restoring the database"
if ! docker compose exec -T db sh -c '
    set -eu
    PGPASSWORD="$POSTGRES_PASSWORD" dropdb -h 127.0.0.1 -U "$POSTGRES_USER" --if-exists --force "$POSTGRES_DB"
    PGPASSWORD="$POSTGRES_PASSWORD" createdb -h 127.0.0.1 -U "$POSTGRES_USER" "$POSTGRES_DB"
    PGPASSWORD="$POSTGRES_PASSWORD" pg_restore -h 127.0.0.1 -U "$POSTGRES_USER" -d "$POSTGRES_DB" --no-owner --no-privileges --exit-on-error -Fc
' < "$tmp/pg_dump.custom"; then
    fail_restore "Restore the database"
fi

printf '%s\n' "==> Restoring files"
if ! docker compose run --rm --no-deps --user 0:0 --entrypoint sh -v "$tmp:/backup:ro" app -c '
    set -eu
    mkdir -p /data /app/uploads /app/app/static/uploads
    find /data -mindepth 1 -delete
    tar -C /data -xf /backup/app_data.tar
    find /app/uploads -mindepth 1 -delete
    tar -C /app/uploads -xf /backup/app_files.tar
    find /app/app/static/uploads -mindepth 1 -delete
    tar -C /app/app/static/uploads -xf /backup/app_static_uploads.tar
'; then
    fail_restore "Restore files"
fi

if ! docker compose run --rm --no-deps init-data; then
    fail_restore "Set data folder permissions"
fi

if [[ "$RESTORED_MODE" == "public" ]]; then
    edge_service="caddy"
else
    edge_service="cloudflared"
fi

printf '==> Starting the app and %s\n' "$edge_service"
if ! docker compose --profile "$RESTORED_MODE" up -d --wait app "$edge_service"; then
    fail_restore "Start the app and $edge_service"
fi

(
    umask 077
    printf 'mode=%s\naddress=%s\n' "$RESTORED_MODE" "$RESTORED_SITE" > "$MARKER_FILE"
)

printf '\n%s\n' "Restore complete."
if [[ -n "$RESTORED_SITE" ]]; then
    printf 'Open: https://%s\n' "$RESTORED_SITE"
fi
if [[ "$RESTORED_MODE" == "tunnel" ]]; then
    printf '%s\n' "In Cloudflare, point the public hostname to http://app:8080."
fi