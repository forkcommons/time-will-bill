#!/usr/bin/env bash
set -euo pipefail

DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
CALLER_PWD="$PWD"
ENV_FILE="$DIR/.env"
MARKER_FILE="$DIR/.env.setup-complete"
ADMIN_MARKER_FILE="$DIR/.env.admin-created"
TOKEN_RETRY_MARKER="$DIR/.env.tunnel-token-retry"

usage() {
    cat <<'EOF'
Set up Time and Billing on a Linux server.

Usage:
  ./setup.sh [options]

Options:
  --site-address HOST      Public web host name, for example time.example.com
  --mode public|tunnel     How people reach the server
  --company-name NAME      Company name
  --timezone ZONE          Time zone, for example America/New_York
  --currency CODE          3-letter currency code (default: USD)
  --admin-username NAME    First admin name (default: admin)
  --password-file FILE     Read the admin password from a file
  --tunnel-token-file FILE Read the Cloudflare tunnel token from a file
  --caddy-tls internal     Optional private TLS mode for tests or a private network
  -h, --help               Show this help

Every answer can also come from the environment:
  SITE_ADDRESS, SETUP_MODE, COMPANY_NAME, TIMEZONE, CURRENCY,
  ADMIN_USERNAME, ADMIN_PASSWORD or ADMIN_PASSWORD_FILE,
  TUNNEL_TOKEN or TUNNEL_TOKEN_FILE, CADDY_TLS.

Passwords and tunnel tokens are never accepted as command-line values.
For the tunnel, point the Cloudflare public hostname at http://app:8080.
EOF
}

die() {
    printf '%s\n' "$*" >&2
    exit 1
}

fail() {
    local step="$1"
    local hint="${2:-}"
    printf '\nSetup failed at: %s\n' "$step" >&2
    if [[ -n "$hint" ]]; then
        printf '%s\n' "$hint" >&2
    fi
    printf 'Fix the problem and run ./setup.sh again. It will keep the existing .env.\n' >&2
    exit 1
}

require_docker() {
    if ! command -v docker >/dev/null 2>&1; then
        printf '%s\n' "Docker is not installed. Install Docker Engine first, then run this again." >&2
        exit 1
    fi
    local compose_version
    compose_version="$(docker compose version --short 2>/dev/null || true)"
    if [[ ! "$compose_version" =~ ^v?([2-9]|[1-9][0-9]+)\. ]]; then
        printf '%s\n' "Docker Compose v2 is not available. Install the Docker Compose plugin, then run this again." >&2
        exit 1
    fi
}

read_env_value() {
    local key="$1"
    local line value
    line="$(grep -m1 -E "^${key}=" "$ENV_FILE" 2>/dev/null || true)"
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

normalize_site_address() {
    local host="$1"
    host="$(printf '%s' "$host" | sed 's/^[[:space:]]*//; s/[[:space:]]*$//')"
    host="${host#https://}"
    host="${host#http://}"
    host="${host%/}"
    host="$(printf '%s' "$host" | tr '[:upper:]' '[:lower:]')"
    printf '%s' "$host"
}

validate_site_address() {
    local host="$1"
    local label
    local -a labels
    [[ -n "$host" ]] || return 1
    [[ ${#host} -le 253 ]] || return 1
    [[ "$host" =~ ^[a-z0-9]([a-z0-9.-]*[a-z0-9])?$ ]] || return 1
    [[ "$host" != *..* ]] || return 1
    IFS='.' read -r -a labels <<< "$host"
    for label in "${labels[@]}"; do
        [[ -n "$label" && ${#label} -le 63 ]] || return 1
        [[ "$label" != -* && "$label" != *- ]] || return 1
    done
}

detect_timezone() {
    local tz=""
    if command -v timedatectl >/dev/null 2>&1; then
        tz="$(timedatectl show -p Timezone --value 2>/dev/null || true)"
    fi
    if [[ -z "$tz" && -r /etc/timezone ]]; then
        tz="$(head -n 1 /etc/timezone 2>/dev/null || true)"
    fi
    if [[ -z "$tz" && -L /etc/localtime ]]; then
        tz="$(readlink -f /etc/localtime 2>/dev/null || true)"
        if [[ "$tz" == */zoneinfo/* ]]; then
            tz="${tz#*/zoneinfo/}"
        else
            tz=""
        fi
    fi
    if [[ -z "$tz" ]]; then
        tz="UTC"
    fi
    printf '%s' "$tz"
}

validate_timezone() {
    local tz="$1"
    [[ -n "$tz" && ${#tz} -le 100 ]] || return 1
    [[ "$tz" =~ ^[A-Za-z0-9_+./-]+$ ]] || return 1
    [[ "$tz" != /* && "$tz" != *..* && "$tz" != *//* ]] || return 1
    if [[ -d /usr/share/zoneinfo ]]; then
        [[ -f "/usr/share/zoneinfo/$tz" ]] || return 1
    fi
}

generate_hex() {
    head -c "$1" /dev/urandom | od -An -tx1 | tr -d ' \n'
}

generate_fernet_key() {
    head -c 32 /dev/urandom | base64 | tr '+/' '-_' | tr -d '\n'
}

replace_env_value() {
    local key="$1"
    local value="$2"
    local tmp_env
    tmp_env="$(mktemp "$DIR/.env.tmp.XXXXXX")" || return 1
    chmod 600 "$tmp_env" 2>/dev/null || true
    if ! ENV_KEY="$key" ENV_VALUE="$value" awk '
        BEGIN {
            key = ENVIRON["ENV_KEY"]
            value = ENVIRON["ENV_VALUE"]
            replaced = 0
        }
        index($0, key "=") == 1 {
            print key "=" value
            replaced = 1
            next
        }
        { print }
        END {
            if (!replaced) {
                print key "=" value
            }
        }
    ' "$ENV_FILE" > "$tmp_env"; then
        rm -f -- "$tmp_env"
        return 1
    fi
    if ! mv -f -- "$tmp_env" "$ENV_FILE"; then
        rm -f -- "$tmp_env"
        return 1
    fi
    chmod 600 "$ENV_FILE" 2>/dev/null || true
}

SITE_ADDRESS="${SITE_ADDRESS:-}"
MODE="${SETUP_MODE:-${MODE:-}}"
COMPANY_NAME="${COMPANY_NAME:-}"
TIMEZONE="${TIMEZONE:-${TZ:-}}"
CURRENCY="${CURRENCY:-}"
ADMIN_USERNAME="${ADMIN_USERNAME:-}"
ADMIN_PASSWORD="${ADMIN_PASSWORD:-}"
ADMIN_PASSWORD_FILE="${ADMIN_PASSWORD_FILE:-}"
TUNNEL_TOKEN="${TUNNEL_TOKEN:-}"
TUNNEL_TOKEN_FILE="${TUNNEL_TOKEN_FILE:-}"
HTTP_PORT="${HTTP_PORT:-80}"
HTTPS_PORT="${HTTPS_PORT:-443}"
CADDY_TLS="${CADDY_TLS:-}"

while [[ $# -gt 0 ]]; do
    case "$1" in
        -h|--help)
            usage
            exit 0
            ;;
        --site-address)
            [[ $# -ge 2 ]] || die "Missing value for --site-address."
            SITE_ADDRESS="$2"
            shift 2
            ;;
        --site-address=*)
            SITE_ADDRESS="${1#*=}"
            shift
            ;;
        --mode)
            [[ $# -ge 2 ]] || die "Missing value for --mode."
            MODE="$2"
            shift 2
            ;;
        --mode=*)
            MODE="${1#*=}"
            shift
            ;;
        --company-name)
            [[ $# -ge 2 ]] || die "Missing value for --company-name."
            COMPANY_NAME="$2"
            shift 2
            ;;
        --company-name=*)
            COMPANY_NAME="${1#*=}"
            shift
            ;;
        --timezone)
            [[ $# -ge 2 ]] || die "Missing value for --timezone."
            TIMEZONE="$2"
            shift 2
            ;;
        --timezone=*)
            TIMEZONE="${1#*=}"
            shift
            ;;
        --currency)
            [[ $# -ge 2 ]] || die "Missing value for --currency."
            CURRENCY="$2"
            shift 2
            ;;
        --currency=*)
            CURRENCY="${1#*=}"
            shift
            ;;
        --admin-username)
            [[ $# -ge 2 ]] || die "Missing value for --admin-username."
            ADMIN_USERNAME="$2"
            shift 2
            ;;
        --admin-username=*)
            ADMIN_USERNAME="${1#*=}"
            shift
            ;;
        --password-file)
            [[ $# -ge 2 ]] || die "Missing value for --password-file."
            ADMIN_PASSWORD_FILE="$2"
            shift 2
            ;;
        --password-file=*)
            ADMIN_PASSWORD_FILE="${1#*=}"
            shift
            ;;
        --tunnel-token-file)
            [[ $# -ge 2 ]] || die "Missing value for --tunnel-token-file."
            TUNNEL_TOKEN_FILE="$2"
            shift 2
            ;;
        --tunnel-token-file=*)
            TUNNEL_TOKEN_FILE="${1#*=}"
            shift
            ;;
        --caddy-tls)
            [[ $# -ge 2 ]] || die "Missing value for --caddy-tls."
            CADDY_TLS="$2"
            shift 2
            ;;
        --caddy-tls=*)
            CADDY_TLS="${1#*=}"
            shift
            ;;
        --password|--admin-password|--token|--tunnel-token|--password=*|--admin-password=*|--token=*|--tunnel-token=*)
            die "Do not pass passwords or tokens on the command line. Use an environment variable or a file."
            ;;
        *)
            printf 'Unknown option: %s\n' "$1" >&2
            printf 'Run ./setup.sh --help for the options.\n' >&2
            exit 2
            ;;
    esac
done

if [[ -f "$ENV_FILE" && -f "$MARKER_FILE" ]]; then
    printf '%s\n' "This server is already set up."
    printf '%s\n' "Use ./update.sh to update, ./backup.sh to back up, or ./restore.sh to restore."
    exit 0
fi

require_docker

is_tty=0
if [[ -t 0 ]]; then
    is_tty=1
fi

RESUME=0
ADMIN_READY=0
ADMIN_REUSED=0
TOKEN_RETRY=0
if [[ -f "$ENV_FILE" && -f "$ADMIN_MARKER_FILE" ]]; then
    ADMIN_READY=1
    if grep -qx 'admin=existing' "$ADMIN_MARKER_FILE" 2>/dev/null; then
        ADMIN_REUSED=1
    fi
fi
if [[ -f "$TOKEN_RETRY_MARKER" ]]; then
    TOKEN_RETRY=1
fi
if [[ -f "$ENV_FILE" ]]; then
    RESUME=1
    printf '%s\n' "Found an unfinished setup. Keeping the existing .env."
    SITE_ADDRESS="$(read_env_value SITE_ADDRESS || true)"
    MODE="$(read_env_value COMPOSE_PROFILES || true)"
    CADDY_TLS="$(read_env_value CADDY_TLS || true)"
    TIMEZONE="$(read_env_value TZ || true)"
    CURRENCY="$(read_env_value CURRENCY || true)"
    if [[ "$TOKEN_RETRY" -eq 0 ]]; then
        TUNNEL_TOKEN="$(read_env_value TUNNEL_TOKEN || true)"
    fi
    for key in SITE_ADDRESS COMPOSE_PROFILES TZ CURRENCY POSTGRES_DB POSTGRES_USER POSTGRES_PASSWORD SECRET_KEY SETTINGS_ENCRYPTION_KEY; do
        if ! value="$(read_env_value "$key" 2>/dev/null)" || [[ -z "$value" ]]; then
            die "The existing .env is missing $key. Fix it or remove it before running setup again."
        fi
    done
fi

if [[ "$RESUME" -eq 0 ]]; then
    if [[ -z "$SITE_ADDRESS" && "$is_tty" -eq 1 ]]; then
        IFS= read -r -p "Web address (for example, time.example.com): " SITE_ADDRESS
    fi
    [[ -n "$SITE_ADDRESS" ]] || die "SITE_ADDRESS is not set. Pass --site-address or set SITE_ADDRESS."
    SITE_ADDRESS="$(normalize_site_address "$SITE_ADDRESS")"
    validate_site_address "$SITE_ADDRESS" || die "Use a plain web address like time.example.com (no port or path)."

    MODE="$(printf '%s' "$MODE" | tr '[:upper:]' '[:lower:]')"
    if [[ -z "$MODE" ]]; then
        if [[ "$is_tty" -eq 1 ]]; then
            while :; do
                IFS= read -r -p "How will people reach it? Type public or tunnel: " MODE
                MODE="$(printf '%s' "$MODE" | tr '[:upper:]' '[:lower:]')"
                case "$MODE" in
                    public|tunnel) break ;;
                    *) printf '%s\n' "Please type public or tunnel." >&2 ;;
                esac
            done
        else
            die "SETUP_MODE is not set. Pass --mode public or --mode tunnel, or set SETUP_MODE."
        fi
    fi
    case "$MODE" in
        public|tunnel) ;;
        *) die "Mode must be public or tunnel." ;;
    esac
fi

MODE="$(printf '%s' "$MODE" | tr '[:upper:]' '[:lower:]')"
case "$MODE" in
    public|tunnel) ;;
    *) die "Mode in the existing .env must be public or tunnel." ;;
esac
validate_site_address "$SITE_ADDRESS" || die "SITE_ADDRESS in the existing .env is not a plain web address like time.example.com."
CADDY_TLS="$(printf '%s' "$CADDY_TLS" | tr '[:upper:]' '[:lower:]')"
for port_value in "$HTTP_PORT" "$HTTPS_PORT"; do
    [[ "$port_value" =~ ^[0-9]{1,5}$ ]] && (( 10#$port_value >= 1 && 10#$port_value <= 65535 )) || die "HTTP_PORT and HTTPS_PORT must be numbers from 1 to 65535."
done

case "$CADDY_TLS" in
    ""|internal) ;;
    *) die "CADDY_TLS may only be empty or internal." ;;
esac

if [[ "$MODE" == "tunnel" ]]; then
    if [[ "$RESUME" -eq 0 || "$TOKEN_RETRY" -eq 1 ]]; then
        if [[ -z "$TUNNEL_TOKEN" ]]; then
            if [[ -n "$TUNNEL_TOKEN_FILE" ]]; then
                TUNNEL_TOKEN_FILE="$(resolve_file "$TUNNEL_TOKEN_FILE")"
                [[ -r "$TUNNEL_TOKEN_FILE" ]] || die "Cannot read the tunnel token file."
                TUNNEL_TOKEN="$(cat "$TUNNEL_TOKEN_FILE")"
            elif [[ "$is_tty" -eq 1 ]]; then
                IFS= read -r -s -p "Cloudflare tunnel token: " TUNNEL_TOKEN
                printf '\n'
            else
                die "TUNNEL_TOKEN is not set. Set TUNNEL_TOKEN or TUNNEL_TOKEN_FILE, or pass --tunnel-token-file."
            fi
        fi
        [[ -n "$TUNNEL_TOKEN" ]] || die "The tunnel token cannot be empty."
        [[ "$TUNNEL_TOKEN" =~ ^[A-Za-z0-9._~+/=-]+$ ]] || die "The tunnel token has characters that cannot be saved safely. Check that you copied it correctly."
        if [[ "$TOKEN_RETRY" -eq 1 ]]; then
            replace_env_value TUNNEL_TOKEN "$TUNNEL_TOKEN" || die "Could not update TUNNEL_TOKEN in .env."
            rm -f -- "$TOKEN_RETRY_MARKER"
        fi
    else
        [[ -n "$TUNNEL_TOKEN" ]] || die "The existing .env has no tunnel token for tunnel mode."
        [[ "$TUNNEL_TOKEN" =~ ^[A-Za-z0-9._~+/=-]+$ ]] || die "The tunnel token in the existing .env has unsupported characters."
    fi
else
    TUNNEL_TOKEN=""
fi

if [[ "$ADMIN_READY" -eq 0 ]]; then
    while :; do
        if [[ -z "$COMPANY_NAME" ]]; then
            if [[ "$is_tty" -eq 1 ]]; then
                IFS= read -r -p "Company name: " COMPANY_NAME
            else
                die "COMPANY_NAME is not set. Pass --company-name or set COMPANY_NAME."
            fi
        fi
        if [[ "$COMPANY_NAME" =~ [^[:space:]] && ${#COMPANY_NAME} -le 200 ]]; then
            break
        fi
        if [[ "$is_tty" -eq 1 ]]; then
            printf '%s\n' "Use 1 to 200 characters." >&2
            COMPANY_NAME=""
            continue
        fi
        if [[ ! "$COMPANY_NAME" =~ [^[:space:]] ]]; then
            die "Company name cannot be empty."
        fi
        die "Company name is too long."
    done
fi

if [[ "$RESUME" -eq 0 ]]; then
    default_timezone="$(detect_timezone)"
    if [[ -z "$TIMEZONE" ]]; then
        if [[ "$is_tty" -eq 1 ]]; then
            IFS= read -r -p "Time zone [$default_timezone]: " TIMEZONE
            if [[ -z "$TIMEZONE" ]]; then
                TIMEZONE="$default_timezone"
            fi
        else
            TIMEZONE="$default_timezone"
            printf 'Using machine time zone: %s\n' "$TIMEZONE"
        fi
    fi
    validate_timezone "$TIMEZONE" || die "Time zone '$TIMEZONE' is not valid. Use a name like America/New_York or UTC."

    if [[ -z "$CURRENCY" ]]; then
        if [[ "$is_tty" -eq 1 ]]; then
            IFS= read -r -p "Currency (3 letters) [USD]: " CURRENCY
            if [[ -z "$CURRENCY" ]]; then
                CURRENCY="USD"
            fi
        else
            CURRENCY="USD"
        fi
    fi
    CURRENCY="$(printf '%s' "$CURRENCY" | tr '[:lower:]' '[:upper:]')"
    [[ "$CURRENCY" =~ ^[A-Z]{3}$ ]] || die "Currency must be 3 letters, like USD."
else
    validate_timezone "$TIMEZONE" || die "TZ in the existing .env is not valid."
    CURRENCY="$(printf '%s' "$CURRENCY" | tr '[:lower:]' '[:upper:]')"
    [[ "$CURRENCY" =~ ^[A-Z]{3}$ ]] || die "CURRENCY in the existing .env must be 3 letters, like USD."
fi

if [[ "$ADMIN_READY" -eq 0 ]]; then
    while :; do
        if [[ -z "$ADMIN_USERNAME" ]]; then
            if [[ "$is_tty" -eq 1 ]]; then
                IFS= read -r -p "Admin name [admin]: " ADMIN_USERNAME
                if [[ -z "$ADMIN_USERNAME" ]]; then
                    ADMIN_USERNAME="admin"
                fi
            else
                ADMIN_USERNAME="admin"
            fi
        fi
        ADMIN_USERNAME="$(printf '%s' "$ADMIN_USERNAME" | tr '[:upper:]' '[:lower:]')"
        if [[ "$ADMIN_USERNAME" =~ ^[a-z0-9._-]{1,100}$ ]]; then
            break
        fi
        if [[ "$is_tty" -eq 1 ]]; then
            printf '%s\n' "Use 1 to 100 letters, numbers, dots, dashes, or underscores." >&2
            ADMIN_USERNAME=""
            continue
        fi
        die "Admin name must use 1 to 100 letters, numbers, dots, dashes, or underscores."
    done

    if [[ -z "$ADMIN_PASSWORD" && -n "$ADMIN_PASSWORD_FILE" ]]; then
        ADMIN_PASSWORD_FILE="$(resolve_file "$ADMIN_PASSWORD_FILE")"
        [[ -r "$ADMIN_PASSWORD_FILE" ]] || die "Cannot read the password file."
        ADMIN_PASSWORD="$(cat "$ADMIN_PASSWORD_FILE")"
    fi

    while :; do
        if [[ -z "$ADMIN_PASSWORD" ]]; then
            if [[ "$is_tty" -eq 1 ]]; then
                IFS= read -r -s -p "Admin password (at least 8 characters): " ADMIN_PASSWORD
                printf '\n'
                IFS= read -r -s -p "Admin password again: " password_again
                printf '\n'
                if [[ "$ADMIN_PASSWORD" != "$password_again" ]]; then
                    printf '%s\n' "The passwords did not match. Try again." >&2
                    unset password_again
                    ADMIN_PASSWORD=""
                    continue
                fi
                unset password_again
            else
                die "ADMIN_PASSWORD is not set. Set ADMIN_PASSWORD or ADMIN_PASSWORD_FILE, or pass --password-file."
            fi
        fi
        if [[ "$ADMIN_PASSWORD" =~ [^[:space:]] && ${#ADMIN_PASSWORD} -ge 8 ]]; then
            break
        fi
        if [[ "$is_tty" -eq 1 ]]; then
            printf '%s\n' "Use at least 8 characters." >&2
            ADMIN_PASSWORD=""
            continue
        fi
        die "Admin password must be at least 8 characters and not only spaces."
    done
else
    ADMIN_USERNAME=""
    ADMIN_PASSWORD=""
    ADMIN_PASSWORD_FILE=""
fi

if [[ -z "$TIMEZONE" ]]; then
    die "The time zone is missing."
fi

if [[ "$RESUME" -eq 0 ]]; then
    command -v od >/dev/null 2>&1 || die "od is needed to make secrets. Install coreutils and try again."
    command -v base64 >/dev/null 2>&1 || die "base64 is needed to make secrets. Install coreutils and try again."
    POSTGRES_PASSWORD="$(generate_hex 24)"
    SECRET_KEY="$(generate_hex 32)"
    METRICS_TOKEN="$(generate_hex 32)"
    SETTINGS_ENCRYPTION_KEY="$(generate_fernet_key)"
    [[ ${#POSTGRES_PASSWORD} -ge 32 ]] || die "Could not make the database password."
    [[ ${#SECRET_KEY} -ge 64 ]] || die "Could not make the app secret."
    [[ ${#SETTINGS_ENCRYPTION_KEY} -eq 44 ]] || die "Could not make the settings key."

    (
        umask 077
        set -o noclobber
        printf '%s\n' \
            "# Time and Billing server settings. Keep this file private." \
            "PROJECT_NAME=time-and-billing" \
            "COMPOSE_PROFILES=$MODE" \
            "SITE_ADDRESS=$SITE_ADDRESS" \
            "CADDY_TLS=$CADDY_TLS" \
            "HTTP_PORT=$HTTP_PORT" \
            "HTTPS_PORT=$HTTPS_PORT" \
            "TZ=$TIMEZONE" \
            "CURRENCY=$CURRENCY" \
            "POSTGRES_DB=timetracker" \
            "POSTGRES_USER=timetracker" \
            "POSTGRES_PASSWORD=$POSTGRES_PASSWORD" \
            "SECRET_KEY=$SECRET_KEY" \
            "METRICS_TOKEN=$METRICS_TOKEN" \
            "SETTINGS_ENCRYPTION_KEY=$SETTINGS_ENCRYPTION_KEY" \
            "TUNNEL_TOKEN=$TUNNEL_TOKEN" \
            > "$ENV_FILE"
    ) || die "Could not create .env. Check that the folder is writable and no .env exists."
    chmod 600 "$ENV_FILE" 2>/dev/null || true
    printf '%s\n' "Saved private settings to .env."
fi

BOOTSTRAP_PY="$(cat <<'PY'
import json
import os
import subprocess
import sys

os.chdir("/app")
sys.path.insert(0, "/app")

raw = sys.stdin.buffer.read()
parts = raw.split(b"\0")
if len(parts) != 6 or parts[-1] != b"":
    print("Setup data is incomplete.", file=sys.stderr)
    sys.exit(1)

try:
    username, password, company_name, timezone, currency = [part.decode("utf-8") for part in parts[:5]]
except UnicodeDecodeError:
    print("Setup data is not valid UTF-8.", file=sys.stderr)
    sys.exit(1)

data = {
    "username": username,
    "password": password,
    "company_name": company_name,
    "timezone": timezone,
    "currency": currency,
}

path = "/tmp/first-setup.json"
fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
try:
    with os.fdopen(fd, "w", encoding="utf-8") as handle:
        json.dump(data, handle, ensure_ascii=False)
    os.chmod(path, 0o600)

    import start

    if not start.wait_for_database():
        print("The database is not ready.", file=sys.stderr)
        sys.exit(1)

    app = start.run_migrations()
    if not app:
        print("Database migrations failed.", file=sys.stderr)
        sys.exit(1)

    env = os.environ.copy()
    env["FLASK_APP"] = "app"
    result = subprocess.run(
        ["flask", "first-setup", "--from-file", path],
        cwd="/app",
        env=env,
        check=False,
    )
    if result.returncode == 0:
        print("First admin created.")
        sys.exit(0)
    if result.returncode == 3:
        sys.exit(3)
    print("The first admin could not be created.", file=sys.stderr)
    sys.exit(result.returncode or 1)
finally:
    try:
        os.remove(path)
    except FileNotFoundError:
        pass
PY
)"

cd "$DIR"

printf '%s\n' "==> Building the app image"
if ! docker compose build app; then
    fail "Build the app image" "Check that Docker is running and this machine can reach its package sources."
fi

printf '%s\n' "==> Starting the database"
if ! docker compose up -d --wait db; then
    fail "Start the database" "Check the database logs with: docker compose logs db"
fi

printf '%s\n' "==> Preparing data folders"
if ! docker compose run --rm --no-deps init-data; then
    fail "Prepare data folders" "Check the output above."
fi

if [[ "$ADMIN_READY" -eq 0 ]]; then
    printf '%s\n' "==> Applying database migrations and creating the first admin"
    set +e
    printf '%s\0' "$ADMIN_USERNAME" "$ADMIN_PASSWORD" "$COMPANY_NAME" "$TIMEZONE" "$CURRENCY" | docker compose run --rm -T --no-deps app python -c "$BOOTSTRAP_PY"
    bootstrap_status="${PIPESTATUS[1]}"
    set -e
    unset ADMIN_PASSWORD
    case "$bootstrap_status" in
        0)
            (
                umask 077
                printf 'admin=%s\n' "$ADMIN_USERNAME" > "$ADMIN_MARKER_FILE"
            ) || die "Could not save the admin setup marker."
            ;;
        3)
            ADMIN_REUSED=1
            (
                umask 077
                printf 'admin=existing\n' > "$ADMIN_MARKER_FILE"
            ) || die "Could not save the admin setup marker."
            printf '%s\n' "An admin already exists. Continuing with that admin."
            ;;
        *)
            fail "Apply database migrations and create the first admin" "Check the output above. The admin name, password, and company name must be valid."
            ;;
    esac
else
    unset ADMIN_PASSWORD
fi

if [[ "$MODE" == "public" ]]; then
    edge_service="caddy"
else
    edge_service="cloudflared"
fi

printf '==> Starting the app and %s\n' "$edge_service"
if ! docker compose --profile "$MODE" up -d --wait app "$edge_service"; then
    app_cid="$(docker compose ps -q app 2>/dev/null || true)"
    app_health=""
    if [[ -n "$app_cid" ]]; then
        app_health="$(docker inspect -f '{{if .State.Health}}{{.State.Health.Status}}{{end}}' "$app_cid" 2>/dev/null || true)"
    fi
    # Blame the token only when the app itself is fine.
    if [[ "$MODE" == "tunnel" && "$app_health" == "healthy" ]]; then
        (
            umask 077
            printf 'retry\n' > "$TOKEN_RETRY_MARKER"
        ) || true
        printf '\nSetup failed at: %s\n' "Start the app and cloudflared" >&2
        printf '%s\n' "The tunnel token is probably wrong. A new run will ask for the token again and keep your other settings." >&2
        exit 1
    fi
    fail "Start the app and $edge_service" "Check the logs with: docker compose logs app $edge_service"
fi

rm -f -- "$TOKEN_RETRY_MARKER"
(
    umask 077
    printf 'mode=%s\naddress=%s\n' "$MODE" "$SITE_ADDRESS" > "$MARKER_FILE"
)

printf '\n%s\n' "Setup is complete."
printf 'Open: https://%s\n' "$SITE_ADDRESS"
if [[ "$MODE" == "tunnel" ]]; then
    printf '%s\n' "In Cloudflare, point the public hostname to http://app:8080."
fi
if [[ "$ADMIN_REUSED" -eq 1 ]]; then
    printf '%s\n' "The admin from your first try is still the one to use."
else
    printf '%s\n' "Sign in with the admin name and password you chose."
fi
printf '%s\n' "Next: run ./backup.sh and keep the backup somewhere safe."
printf '%s\n' "To update later, run ./update.sh."