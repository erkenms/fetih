#!/usr/bin/env bash
# Asks for a machine's secrets and starts what needs them: deploy/secrets.sh root@HOST
# What is left empty stays as it is there.
set -euo pipefail
host=$1
ask() { read -rsp "$1: " "$2"; echo >&2; }
# Writes what it is given to the secret $1.
put() { ssh "$host" "umask 077; mkdir -p /var/lib/fetih/secrets; cat >/var/lib/fetih/secrets/$1"; }

ask "Cloudflare Tunnel token" token
ask "Cloudflare API token that may edit fetihoyun.com's DNS" dns
ask "Resend API key that may send from fetihoyun.com" mail
ask "R2 endpoint, https:// without the bucket" endpoint
ask "Key ID for fetihoyun-backup" id
ask "Its secret" secret
[ -z "$token" ] || printf 'TUNNEL_TOKEN=%s\n' "$token" | put tunnel.env
[ -z "$dns" ] || printf 'CLOUDFLARE_DNS_API_TOKEN=%s\n' "$dns" | put acme.env
[ -z "$mail" ] || printf 'RESEND_KEY=%s\n' "$mail" | put mail.env
[ -z "$endpoint$id$secret" ] ||
  printf 'R2_ENDPOINT=%s\nR2_KEY_ID=%s\nR2_SECRET=%s\n' "$endpoint" "$id" "$secret" | put backup.env
ssh "$host" "systemctl restart fetih-tunnel fetih-web &&
  systemctl start fetih-backup acme-order-renew-game.fetihoyun.com"
echo "the tunnel runs, a backup is in R2, and browsers can play"
