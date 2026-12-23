#!/usr/bin/env bash
# Puts the server and the website, as they are in this folder, on the machine:
#   deploy/deploy.sh root@HOST          the programs and the machine's settings
#   deploy/deploy.sh root@HOST --pack   also build/pack and the website's art
# If they don't come up, the programs before them go back, but not the pack. Players must get a client built from
# the same commit: `publish release`.
# It needs Nix on Linux, so the "Publish" workflow runs it. The machine itself never compiles:
# that takes all of its memory.
set -euo pipefail
host=$1 pack=${2:-}
cd "$(dirname "$0")/.."
state=/var/lib/fetih

on() { ssh -o BatchMode=yes -o ConnectTimeout=10 "$host" "$@"; }

schema=$(sed -n 's/^const SCHEMA: i64 = \([0-9]*\);/\1/p' crates/store/src/lib.rs)
held=$(on "[ ! -e $state/fetih.db ] || sqlite3 $state/fetih.db 'PRAGMA user_version'")
if [ "${held:-0}" -gt "$schema" ]; then
  echo "the machine's database has schema $held, newer than this code's $schema: nothing changed" >&2
  exit 1
fi
upgrade=no
[ "${held:-$schema}" = "$schema" ] || upgrade=yes

system=$(nix build --no-link --print-out-paths .#nixosConfigurations.fetih.config.system.build.toplevel)
nix copy --substitute-on-destination --to "ssh://$host" "$system"

if [ "$pack" = --pack ]; then
  # Without the maps' pictures, 3 GB that only the game draws.
  on "mkdir -p $state/pack $state/web-art"
  rsync -rt --delete --exclude textures.bc7 --exclude index.txt build/pack/ "$host:$state/pack/"
  rsync -rt --delete assets/game/web/ "$host:$state/web-art/"
  on "chmod -R a+rX $state/pack $state/web-art"
fi

on "bash -s $system $upgrade $pack" <<'THERE'
set -uo pipefail
new=$1 upgrade=$2 pack=${3:-}
old=$(readlink -f /run/current-system)
state=/var/lib/fetih
[ ! -e $state/secrets/backup.env ] || [ ! -e $state/fetih.db ] ||
  ! systemctl cat fetih-backup >/dev/null 2>&1 || systemctl start fetih-backup || exit 1

go() { nix-env -p /nix/var/nix/profiles/system --set "$1" && "$1/bin/switch-to-configuration" switch; }
works() {
  for _ in $(seq 30); do
    if systemctl is-active -q fetih-server fetih-web && ss -Hltn 'sport = :5816' | grep -q . &&
      curl -fsS -o /dev/null -m 5 http://127.0.0.1:8080/; then return 0; fi
    sleep 1
  done
  return 1
}

# The programs before can't read a database that the new ones have upgraded.
if [ "$upgrade" = yes ]; then
  kept=$state/before-upgrade-$(date -u +%Y%m%dT%H%M%SZ)
  systemctl stop fetih-server fetih-web
  mkdir "$kept" && cp -p $state/fetih.db* "$kept/" || { systemctl start fetih-server fetih-web; exit 1; }
fi

# It also fails for a unit of no matter here, such as the tunnel: what runs is what counts.
go "$new"
if [ "$(readlink -f /run/current-system)" = "$new" ] && { [ -z "$pack" ] || systemctl restart fetih-server fetih-web; } && works; then
  echo "running $new"
  exit
fi
journalctl -u fetih-server -u fetih-web -n 30 --no-pager
echo "it didn't come up: going back to $old" >&2
if [ "$upgrade" = yes ]; then
  systemctl stop fetih-server fetih-web
  rm -f $state/fetih.db*
  cp -p "$kept"/* $state/
fi
go "$old"
works && echo "the one before runs again" >&2
exit 1
THERE
