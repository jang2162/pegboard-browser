#!/usr/bin/env bash
# The supported deployment, checked on this machine: a fresh clone of the committed HEAD,
# `docker compose up -d --build` with local-only values, then the CLI end to end against it
# (tests/compose_e2e.rs: login with the bootstrap code, a relay paired and approved, a
# remote session through the tunnel, the settings sync round trip), for both variants:
#   caddy  Caddy in front with its own CA (PEGBOARD_TLS=internal) on https://localhost:PORT
#   proxy  no Caddy: the server's loopback port, health only (a host proxy would sit there)
# Everything is taken down (`down -v --rmi local`) and the clone removed, also on failure.
# Ports: 18443 (Caddy https), 18081 (Caddy http), 18080 (the server's loopback port).
# PEGBOARD_E2E_TMPFS_DATA=1 puts the server's /data on a tmpfs (compose.override.yaml in the
# clone) for a Docker VM whose disk has no room left for a non-root user.
set -euo pipefail

repo=$(git -C "$(dirname "$0")/.." rev-parse --show-toplevel)
# Under the checkout's target/ (git-ignored): Docker Desktop and colima share the home
# directory with their VM, not $TMPDIR, and compose bind-mounts the Caddyfile.
mkdir -p "$repo/target"
work=$(mktemp -d "$repo/target/compose-e2e.XXXXXX")
project="pegboard-e2e-$$"
clone="$work/pegboard"

compose() { (cd "$clone" && docker compose "$@"); }
cleanup() {
  if [ -d "$clone" ]; then
    compose --profile caddy down -v --rmi local --remove-orphans >/dev/null 2>&1 || true
  fi
  rm -rf "$work"
}
trap cleanup EXIT

git clone -q "$repo" "$clone"
echo "clone of $(git -C "$clone" rev-parse --short HEAD) in a temporary directory"
# The clone carries no deployment values: .env is git-ignored.
test ! -e "$clone/.env"

write_env() { # $1 = caddy | proxy
  sed -e 's/^PEGBOARD_DOMAIN=.*/PEGBOARD_DOMAIN=localhost/' \
      -e 's/^PEGBOARD_TLS=.*/PEGBOARD_TLS=internal/' \
      -e "s/^COMPOSE_PROFILES=.*/COMPOSE_PROFILES=$([ "$1" = caddy ] && echo caddy)/" \
      "$clone/.env.example" > "$clone/.env"
  cat >> "$clone/.env" <<EOT
COMPOSE_PROJECT_NAME=$project
PEGBOARD_PUBLIC_URL=https://localhost:18443
PEGBOARD_HTTPS_PORT=18443
PEGBOARD_HTTP_PORT=18081
PEGBOARD_PROXY_LISTEN=127.0.0.1:18080
EOT
  if [ "${PEGBOARD_E2E_TMPFS_DATA:-}" = 1 ]; then
    cat > "$clone/compose.override.yaml" <<'EOT'
services:
  server:
    volumes: !override []
    tmpfs:
      - /tmp
      - /data:uid=65532,gid=65532,mode=0700
EOT
  fi
}

wait_for() { # $1 = what, then the command
  local what=$1; shift
  for _ in $(seq 1 120); do
    if "$@" >/dev/null 2>&1; then return 0; fi
    sleep 1
  done
  echo "timed out waiting for $what" >&2
  compose logs --tail 50 >&2 || true
  return 1
}

# --- caddy -------------------------------------------------------------------------------
write_env caddy
compose up -d --build
wait_for "the server's health" curl -fsS http://127.0.0.1:18080/v1/health
# Caddy makes its CA and the certificate on the first TLS handshake.
wait_for "Caddy's TLS" curl -ksSf https://localhost:18443/v1/health
compose exec -T caddy cat /data/caddy/pki/authorities/local/root.crt > "$work/ca.pem"
curl -fsS --cacert "$work/ca.pem" https://localhost:18443/v1/health; echo
# The hardening is in force.
for s in server caddy; do
  id=$(compose ps -q "$s")
  docker inspect -f "$s read_only={{.HostConfig.ReadonlyRootfs}} cap_drop={{.HostConfig.CapDrop}} opts={{.HostConfig.SecurityOpt}}" "$id"
done
test "$(docker inspect -f '{{.Config.User}}' "$(compose ps -q server)")" = nonroot
# The server's port is on loopback only.
docker port "$(compose ps -q server)" | grep -qx '8443/tcp -> 127.0.0.1:18080'
# The first account's bootstrap code, from the server's shell (not the logs).
code=$(compose exec -T server pegboard-server account add me 2>/dev/null | tr -d '\r\n')
test -n "$code"
if compose logs server 2>&1 | grep -qF "$code"; then
  echo "the bootstrap code is in the server's log" >&2; exit 1
fi
(cd "$repo" && PEGBOARD_E2E_URL=https://localhost:18443 PEGBOARD_E2E_CA="$work/ca.pem" \
  PEGBOARD_E2E_CODE="$code" cargo test -q -p pegboard-cli --test compose_e2e -- --ignored --nocapture)
# The audit saw it (the stream through the tunnel).
compose exec -T server pegboard-server audit --account me | grep -q 'stream.open'
# The settings blob went up (phase 5), and its content never reached the server's log.
compose exec -T server pegboard-server audit --account me | grep -q 'blob.put'
if compose logs server 2>&1 | grep -qF 'settings-e2e.example'; then
  echo "the synced settings are in the server's log" >&2; exit 1
fi
compose exec -T server pegboard-server check
compose --profile caddy down -v --rmi local

# --- proxy (no Caddy) --------------------------------------------------------------------
write_env proxy
compose up -d --build
wait_for "the server's health" curl -fsS http://127.0.0.1:18080/v1/health
test -z "$(compose ps -q caddy)"
compose exec -T server pegboard-server account add me >/dev/null
compose --profile caddy down -v --rmi local

echo "compose e2e: ok"
