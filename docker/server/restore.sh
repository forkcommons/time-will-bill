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
  ./restore.sh [--yes] [--no-safety-backup] <backup-file.tar.gz>

The backup contains the database, uploaded files, app data, and .env.
Restore checks the backup, asks before replacing data, and saves a safety backup first.
Use --no-safety-backup to skip that backup. Use --yes for automation.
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

has_current_data() {
    local project volume
    project="$(read_env_value PROJECT_NAME 2>/dev/null || true)"
    project="${project:-time-and-billing}"
    for volume in db_data app_data app_files app_static_uploads; do
        if docker volume inspect "${project}_${volume}" >/dev/null 2>&1; then
            return 0
        fi
    done
    return 1
}

check_free_folder() {
    local folder="$1"
    local needed_kb="$2"
    local free_kb
    free_kb="$(df -Pk "$folder" | awk 'NR == 2 { print $4 }')"
    if ! [[ "$free_kb" =~ ^[0-9]+$ ]]; then
        die "Could not check free disk space."
    fi
    if (( free_kb < needed_kb )); then
        die "Not enough free disk space in $folder. Free up about $(( (needed_kb - free_kb + 1023) / 1024 )) MB, then try again."
    fi
}

check_free_space() {
    local backup_kb needed_kb docker_root
    backup_kb="$(du -ck "$tmp/app_data.tar" "$tmp/app_files.tar" "$tmp/app_static_uploads.tar" "$tmp/pg_dump.custom" | awk 'END { print $1 }')"
    if ! [[ "$backup_kb" =~ ^[0-9]+$ ]]; then
        die "Could not check the backup size."
    fi
    needed_kb=$((backup_kb * 2))
    check_free_folder "$tmp" "$needed_kb"
    check_free_folder "$DIR" "$needed_kb"
    docker_root="$(docker info --format '{{.DockerRootDir}}' 2>/dev/null || true)"
    if [[ -n "$docker_root" && -d "$docker_root" ]]; then
        check_free_folder "$docker_root" "$needed_kb"
    fi
}

ASSUME_YES=0
SKIP_SAFETY_BACKUP=0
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
        --no-safety-backup)
            SKIP_SAFETY_BACKUP=1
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

[[ -n "$ARCHIVE" ]] || die "Usage: ./restore.sh [--yes] [--no-safety-backup] <backup-file.tar.gz>"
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

# Look for current data first: the check below makes an empty database volume.
HAD_CURRENT_DATA=0
if has_current_data; then
    HAD_CURRENT_DATA=1
fi

printf '%s\n' "==> Checking the backup files"
for name in app_data.tar app_files.tar app_static_uploads.tar; do
    if ! tar -tzf "$tmp/$name" >/dev/null 2>&1; then
        if ! tar -tf "$tmp/$name" >/dev/null 2>&1; then
            die "The backup file has a damaged $name."
        fi
    fi
done

if ! docker compose --env-file "$tmp/.env" run --rm --no-deps -T -v "$tmp:/backup:ro" --entrypoint pg_restore db --list /backup/pg_dump.custom >/dev/null; then
    die "The database backup is damaged."
fi

check_free_space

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

if [[ "$SKIP_SAFETY_BACKUP" -eq 1 ]]; then
    printf '%s\n' "Skipping the safety backup."
elif [[ "$HAD_CURRENT_DATA" -eq 1 ]]; then
    if [[ ! -f "$ENV_FILE" ]]; then
        die "Current data exists, but .env is missing. Restore .env first or use --no-safety-backup."
    fi
    db_cid="$(docker compose ps -q db 2>/dev/null || true)"
    if [[ -z "$db_cid" ]] || [[ "$(docker inspect -f '{{.State.Running}}' "$db_cid" 2>/dev/null || true)" != "true" ]]; then
        printf '%s\n' "==> Starting the current database for the safety backup"
        if ! docker compose up -d --wait db; then
            die "Could not start the current database for a safety backup. Nothing was changed."
        fi
    fi
    printf '%s\n' "==> Saving a safety backup of current data"
    if ! backup_out="$(bash "$DIR/backup.sh")"; then
        die "Could not make a safety backup. Nothing was changed. Use --no-safety-backup to skip it."
    fi
    safety_backup="$(printf '%s\n' "$backup_out" | tail -n 1)"
    if [[ -z "$safety_backup" || ! -f "$safety_backup" ]]; then
        die "Could not find the safety backup file. Nothing was changed. Use --no-safety-backup to skip it."
    fi
    printf 'Safety backup saved: %s\n' "$safety_backup"
else
    printf '%s\n' "No current data found. Skipping the safety backup."
fi

# Build first: when it fails, the current server keeps running.
printf '%s\n' "==> Building the app image"
if ! docker compose --env-file "$tmp/.env" --profile "$RESTORED_MODE" build app; then
    die "Could not build the app image. The existing .env and data were not changed."
fi

if [[ -f "$ENV_FILE" ]]; then
    printf '%s\n' "==> Stopping the server"
    if ! docker compose --profile public --profile tunnel stop; then
        die "Could not stop the server. Nothing was replaced."
    fi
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

printf '%s\n' "==> Updating the database password"
if ! docker compose exec -T db sh -c '
    set -eu
    psql -X -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d postgres
' <<'SQL'
\getenv app_user POSTGRES_USER
\getenv app_password POSTGRES_PASSWORD
ALTER USER :"app_user" WITH PASSWORD :'app_password';
SQL
then
    fail_restore "Set the database password"
fi

restore_stamp="$(date -u +%Y%m%d%H%M%S)"
new_db="timetracker_restore_${restore_stamp}_$$"
old_db="timetracker_old_${restore_stamp}_$$"

printf '%s\n' "==> Restoring the database"
if ! docker compose exec -T db sh -c '
    set -eu
    dropdb --if-exists --force -U "$POSTGRES_USER" "$1"
    createdb -U "$POSTGRES_USER" "$1"
' sh "$new_db"; then
    fail_restore "Create the new database"
fi

if ! docker compose exec -T db sh -c '
    set -eu
    pg_restore -U "$POSTGRES_USER" -d "$1" --no-owner --no-privileges --exit-on-error -Fc
' sh "$new_db" < "$tmp/pg_dump.custom"; then
    docker compose exec -T db sh -c 'dropdb --if-exists --force -U "$POSTGRES_USER" "$1" >/dev/null 2>&1 || true' sh "$new_db" || true
    fail_restore "Restore the database"
fi

printf '%s\n' "==> Switching to the restored database"
if ! docker compose exec -T -e RESTORE_NEW_DB="$new_db" -e RESTORE_OLD_DB="$old_db" db sh -c '
    set -eu
    psql -X -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d postgres
' <<'SQL'
\getenv target_db POSTGRES_DB
\getenv new_db RESTORE_NEW_DB
\getenv old_db RESTORE_OLD_DB
SELECT format('DROP DATABASE IF EXISTS %I WITH (FORCE)', :'old_db') \gexec
SELECT format('ALTER DATABASE %I RENAME TO %I', :'target_db', :'old_db')
  WHERE EXISTS (SELECT 1 FROM pg_database WHERE datname = :'target_db') \gexec
SELECT format('ALTER DATABASE %I RENAME TO %I', :'new_db', :'target_db') \gexec
SELECT format('DROP DATABASE %I WITH (FORCE)', :'old_db')
  WHERE EXISTS (SELECT 1 FROM pg_database WHERE datname = :'old_db') \gexec
SQL
then
    fail_restore "Switch to the restored database"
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