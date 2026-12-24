#!/usr/bin/env bash
set -euo pipefail

DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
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

fail_update() {
    local step="$1"
    local backup_file="$2"
    printf '\nUpdate failed at: %s\n' "$step" >&2
    printf 'Backup: %s\n' "$backup_file" >&2
    printf '%s\n' "To go back: restore your previous app code in this folder, then run:" >&2
    printf '  ./restore.sh --yes "%s"\n' "$backup_file" >&2
    printf '%s\n' "Check the logs with: docker compose logs app" >&2
    exit 1
}

[[ -f "$ENV_FILE" ]] || die "This server is not set up yet. Run ./setup.sh first."
require_docker

mode="$(read_env_value COMPOSE_PROFILES || true)"
if [[ "$mode" != "public" && "$mode" != "tunnel" ]]; then
    token="$(read_env_value TUNNEL_TOKEN || true)"
    if [[ -n "$token" ]]; then
        mode="tunnel"
    else
        mode="public"
    fi
fi
site="$(read_env_value SITE_ADDRESS || true)"

cd "$DIR"

printf '%s\n' "==> Backing up data"
if ! backup_out="$(bash "$DIR/backup.sh")"; then
    printf '%s\n' "Update stopped: the backup failed, so nothing was changed." >&2
    exit 1
fi
printf '%s\n' "$backup_out" >&2
backup_file="$(printf '%s\n' "$backup_out" | tail -n 1)"
if [[ -z "$backup_file" || ! -f "$backup_file" ]]; then
    printf '%s\n' "Update stopped: no backup file was made, so nothing was changed." >&2
    exit 1
fi

printf '%s\n' "==> Rebuilding the app image"
if ! docker compose build app; then
    fail_update "Rebuild the app image" "$backup_file"
fi

if [[ "$mode" == "public" ]]; then
    edge_service="caddy"
else
    edge_service="cloudflared"
fi

printf '==> Restarting the app and %s\n' "$edge_service"
if ! docker compose --profile "$mode" up -d --wait app "$edge_service"; then
    fail_update "Restart the app and $edge_service" "$backup_file"
fi

printf '\n%s\n' "Update complete."
if [[ -n "$site" ]]; then
    printf 'Open: https://%s\n' "$site"
fi