#!/usr/bin/env bash
# Asks for a new machine's secrets and starts what needs them: deploy/secrets.sh root@HOST
set -euo pipefail
ask() { read -rsp "$1: " "$2"; echo >&2; }

ask "Cloudflare Tunnel token" token
ask "R2 endpoint, https:// without the bucket" endpoint
ask "Key ID for fetihoyun-backup" id
ask "Its secret" secret
printf 'TUNNEL_TOKEN=%s\n' "$token" | ssh "$1" "umask 077
  mkdir -p -m 700 /var/lib/fetih/secrets
  cat >/var/lib/fetih/secrets/tunnel.env"
printf 'R2_ENDPOINT=%s\nR2_KEY_ID=%s\nR2_SECRET=%s\n' "$endpoint" "$id" "$secret" |
  ssh "$1" "umask 077; cat >/var/lib/fetih/secrets/backup.env"
ssh "$1" "systemctl restart fetih-tunnel && systemctl start fetih-backup"
echo "the tunnel runs, and a backup is in R2"
