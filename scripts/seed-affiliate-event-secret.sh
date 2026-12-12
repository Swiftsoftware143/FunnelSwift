#!/usr/bin/env bash
# Seed FunnelSwift's per-sender affiliate event secrets (kanban t_15c98d09).
#
# THE PROBLEM THIS SOLVES: the affiliate programme's status receiver
# (`POST /api/internal/events/user-upgraded`) authenticates a sibling app by the HMAC it already
# holds. Each target app keeps that value in its OWN `admin_settings.affiliate_hmac_secret`
# (MissedCall Respondr and ADASwift hold DIFFERENT values — measured 2026-12-12), so the flagship has
# to hold one copy per sender, under `affiliate_hmac_secret:<target_app_slug>`.
#
# It reads each source app's stored value with the fleet's superuser DSN (read-only) and upserts the
# copy into FunnelSwift's own `admin_settings`. The secret never appears in argv or in this file: it
# travels through a pipe.
#
# Usage:
#   scripts/seed-affiliate-event-secret.sh                 # seed missedcallrespondr + adaswift
#   scripts/seed-affiliate-event-secret.sh missedcallrespondr
#
# Re-running is safe and idempotent: a value that has not changed is left alone.
set -euo pipefail

APP_DIR="${APP_DIR:-/opt/swift/apps/FunnelSwift}"
ENV_FILE="${ENV_FILE:-/etc/swift/env/funnelswift.env}"

# The superuser DSN (role swift) — app roles cannot read another app's database.
set -a
# shellcheck disable=SC1090
. "$ENV_FILE"
set +a
BASE="${MIGRATION_DATABASE_URL%/*}"
if [ -z "${BASE:-}" ]; then
  echo "seed-affiliate-event-secret: MIGRATION_DATABASE_URL is not set in $ENV_FILE" >&2
  exit 1
fi
BASE="${BASE/localhost/127.0.0.1}"
DST="${BASE}/funnelswift"

APPS=("$@")
if [ "${#APPS[@]}" -eq 0 ]; then
  APPS=(missedcallrespondr adaswift)
fi

fail=0
for slug in "${APPS[@]}"; do
  case "$slug" in
    *[!a-z0-9_-]*|"")
      echo "seed-affiliate-event-secret: '$slug' is not a lowercase app slug" >&2
      fail=1
      continue
      ;;
  esac
  src="${BASE}/${slug}"
  if ! secret="$(psql "$src" -tAqX -v ON_ERROR_STOP=1 \
    -c "SELECT value #>> '{}' FROM admin_settings WHERE key = 'affiliate_hmac_secret'" 2>&1)"; then
    echo "seed-affiliate-event-secret: ${slug}: could not read the source database — $secret" >&2
    fail=1
    continue
  fi
  secret="$(printf '%s' "$secret" | tr -d '\r\n' | sed -e 's/^[[:space:]]*//' -e 's/[[:space:]]*$//')"
  if [ -z "$secret" ]; then
    echo "seed-affiliate-event-secret: ${slug}: no admin_settings.affiliate_hmac_secret stored — nothing to copy" >&2
    fail=1
    continue
  fi
  # Only a plain token is ever interpolated into SQL. Anything else is refused, never escaped-and-hoped.
  case "$secret" in
    *[!A-Za-z0-9+/=_.:-]*)
      echo "seed-affiliate-event-secret: ${slug}: stored secret holds unexpected characters — refused" >&2
      fail=1
      continue
      ;;
  esac
  if [ "${#secret}" -lt 8 ] || [ "${#secret}" -gt 256 ]; then
    echo "seed-affiliate-event-secret: ${slug}: stored secret length ${#secret} is outside 8..256 — refused" >&2
    fail=1
    continue
  fi

  # ON CONFLICT: a re-run with the same value writes nothing; a rotated value replaces it.
  printf "%s\n" \
    "INSERT INTO admin_settings (key, value, description) VALUES ('affiliate_hmac_secret:${slug}', to_jsonb('${secret}'::text), 'HMAC secret the ${slug} app signs affiliate status events with (kanban t_15c98d09)') ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW() WHERE admin_settings.value IS DISTINCT FROM EXCLUDED.value;" \
    | psql "$DST" -qX -v ON_ERROR_STOP=1 >/dev/null
  echo "seeded affiliate_hmac_secret:${slug} (len ${#secret})"
done

exit "$fail"
