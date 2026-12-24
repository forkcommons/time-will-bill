#!/usr/bin/env bash
set -euo pipefail

DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
CALLER_PWD="$PWD"
ENV_FILE="$DIR/.env"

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

[[ -f "$ENV_FILE" ]] || die "This server is not set up yet. Run ./setup.sh first."
require_docker

backup_dir="${BACKUP_DIR:-$DIR/backups}"
if [[ "$backup_dir" != /* ]]; then
    backup_dir="$CALLER_PWD/$backup_dir"
fi

cd "$DIR"

db_cid="$(docker compose ps -q db 2>/dev/null || true)"
if [[ -z "$db_cid" ]] || [[ "$(docker inspect -f '{{.State.Running}}' "$db_cid" 2>/dev/null || true)" != "true" ]]; then
    die "The database is not running. Start the server first, then try again."
fi

mkdir -p -- "$backup_dir" || die "Could not create the backup folder: $backup_dir"
chmod 700 "$backup_dir" 2>/dev/null || true

stamp="$(date -u +%Y%m%d-%H%M%S)"
archive="$backup_dir/time-and-billing-$stamp.tar.gz"
n=1
while [[ -e "$archive" ]]; do
    archive="$backup_dir/time-and-billing-$stamp-$n.tar.gz"
    n=$((n + 1))
done

tmp="$(mktemp -d)" || die "Could not create a temporary folder."
chmod 700 "$tmp"
cleanup() {
    if [[ -n "${tmp:-}" && -d "$tmp" ]]; then
        rm -rf -- "$tmp"
    fi
}
trap cleanup EXIT

cp -- "$ENV_FILE" "$tmp/.env" || die "Could not copy .env into the backup."
chmod 600 "$tmp/.env"

printf '%s\n' "==> Dumping the database" >&2
if ! docker compose exec -T db sh -c 'PGPASSWORD="$POSTGRES_PASSWORD" pg_dump -h 127.0.0.1 -U "$POSTGRES_USER" -d "$POSTGRES_DB" -Fc --no-owner --no-privileges' > "$tmp/pg_dump.custom"; then
    printf '%s\n' "Backup failed at: dump the database." >&2
    exit 1
fi

printf '%s\n' "==> Saving data volumes" >&2
if ! docker compose run --rm --no-deps --user 0:0 --entrypoint sh -v "$tmp:/backup" app -c '
    set -eu
    tar -C /data -cf /backup/app_data.tar .
    tar -C /app/uploads -cf /backup/app_files.tar .
    tar -C /app/app/static/uploads -cf /backup/app_static_uploads.tar .
' >&2; then
    printf '%s\n' "Backup failed at: save the data volumes." >&2
    exit 1
fi

for name in .env pg_dump.custom app_data.tar app_files.tar app_static_uploads.tar; do
    if [[ ! -s "$tmp/$name" ]]; then
        printf 'Backup failed: %s is empty.\n' "$name" >&2
        exit 1
    fi
done

printf '%s\n' "==> Compressing the backup" >&2
if ! (
    umask 077
    tar -C "$tmp" -czf "$archive" .env pg_dump.custom app_data.tar app_files.tar app_static_uploads.tar
); then
    rm -f -- "$archive"
    printf '%s\n' "Backup failed at: compress the backup." >&2
    exit 1
fi
chmod 600 "$archive"

printf 'Backup saved: %s\n' "$archive" >&2
printf '%s\n' "$archive"