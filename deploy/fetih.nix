# The game server, the website and their backups. What isn't in this repo is in /var/lib/fetih:
#   fetih.db     accounts and heroes
#   log.db       what happened; its backups are made daily and kept a week
#   pack/        `build/pack`, sent by deploy.sh
#   web-art/     `assets/game/web`, sent by deploy.sh
#   secrets/     backup.env: R2_ENDPOINT, R2_KEY_ID and R2_SECRET, for the backups' bucket
#                acme.env: CLOUDFLARE_DNS_API_TOKEN, which may edit the domain's DNS, for the
#                certificate of the game server's address
#                mail.env: RESEND_KEY, which may send mails from fetihoyun.com
#                tunnel.env: TUNNEL_TOKEN, of the Cloudflare Tunnel to http://localhost:8080
{
  pkgs,
  lib,
  server,
  web,
  sheet,
  ...
}:
let
  state = "/var/lib/fetih";
  db = "${state}/fetih.db";
  log = "${state}/log.db";
  bucket = "fetihoyun-backup";
  # The game server's own address: in Cloudflare's DNS, but not behind its proxy.
  host = "game.fetihoyun.com";

  # The website's files, with its texts and art where it looks for them.
  site = pkgs.runCommand "fetih-site" { } ''
    mkdir -p $out/assets/game
    cp -r ${../web} $out/web
    cp -r ${../design} $out/design
    install -D ${../data/lang/en/web.toml} $out/data/lang/en/web.toml
    install -D ${../data/lang/tr/web.toml} $out/data/lang/tr/web.toml
    ln -s ${state}/web-art $out/assets/game/web
  '';

  r2 = ''
    export RCLONE_CONFIG=/dev/null RCLONE_S3_PROVIDER=Cloudflare RCLONE_S3_NO_CHECK_BUCKET=true
    export RCLONE_S3_ENDPOINT="$R2_ENDPOINT" RCLONE_S3_REGION=auto
    export RCLONE_S3_ACCESS_KEY_ID="$R2_KEY_ID" RCLONE_S3_SECRET_ACCESS_KEY="$R2_SECRET"
    bucket=''${BACKUPS:-:s3:${bucket}}
  '';
  tools = with pkgs; [
    coreutils
    rclone
    sqlite
    zstd
  ];
  backup = pkgs.writeShellApplication {
    name = "fetih-backup";
    runtimeInputs = tools;
    text = ''
      ${r2}
      dir=$(mktemp -d)
      trap 'rm -rf "$dir"' EXIT
      sqlite3 -readonly ${db} ".timeout 20000" ".backup '$dir/fetih.db'"
      [ "$(sqlite3 "$dir/fetih.db" 'PRAGMA quick_check')" = ok ]
      zstd -q --rm "$dir/fetih.db"
      name=$(date -u +%Y-%m-%d/%H%M%SZ).db.zst
      rclone copyto "$dir/fetih.db.zst" "$bucket/$name"
      echo "$name"
    '';
  };
  backupLog = pkgs.writeShellApplication {
    name = "fetih-backup-log";
    runtimeInputs = tools;
    text = ''
      ${r2}
      # Big: on the disk, not in memory. What a run that was stopped left goes first.
      dir=${state}/backup-log
      rm -rf "$dir"
      trap 'rm -rf "$dir"' EXIT
      mkdir "$dir"
      # `.backup` would begin anew each time the game writes.
      sqlite3 ${log} ".timeout 20000" "VACUUM INTO '$dir/log.db'"
      zstd -q --rm "$dir/log.db"
      name=log/$(date -u +%Y-%m-%d/%H%M%SZ).db.zst
      rclone copyto "$dir/log.db.zst" "$bucket/$name"
      # An hour less than the week: else one made a little late stays a day more.
      rclone delete --min-age 167h "$bucket/log"
      echo "$name"
    '';
  };
  restore = pkgs.writeShellApplication {
    name = "fetih-restore";
    runtimeInputs = tools ++ [ pkgs.systemd ];
    text = ''
      # fetih-restore: names the backups. fetih-restore NAME: puts one in place of the database,
      # or of the log if it is one of log/.
      set -a
      # shellcheck disable=SC1091
      [ -n "''${BACKUPS:-}" ] || . ${state}/secrets/backup.env
      set +a
      ${r2}
      if [ $# = 0 ]; then
        rclone lsf -R --files-only "$bucket" | sort
        exit
      fi
      case $1 in
        log/*) db=${log} ;;
        *) db=${db} ;;
      esac
      dir=$(mktemp -d ${state}/restore.XXXXXX)
      trap 'rm -rf "$dir"' EXIT
      rclone copyto "$bucket/$1" "$dir/fetih.db.zst"
      zstd -q -d "$dir/fetih.db.zst"
      [ "$(sqlite3 "$dir/fetih.db" 'PRAGMA integrity_check')" = ok ]
      chown fetih:fetih "$dir/fetih.db"
      systemctl stop fetih-server fetih-web
      old=${state}/before-restore-$(date -u +%Y%m%dT%H%M%SZ)
      mkdir "$old"
      for file in "$db"*; do
        [ ! -e "$file" ] || mv "$file" "$old/"
      done
      mv "$dir/fetih.db" "$db"
      systemctl start fetih-server fetih-web
      echo "restored $1; the database it replaced is in $old"
    '';
  };

  service = {
    wantedBy = [ "multi-user.target" ];
    after = [ "network.target" ];
    # Before the first deployment there is no pack to run on.
    unitConfig.ConditionPathExists = "${state}/pack/files.txt";
    environment.FETIH_PACK = "${state}/pack";
    serviceConfig = {
      User = "fetih";
      ReadWritePaths = [ state ];
      UMask = "0027";
      Restart = "always";
      RestartSec = 2;
      NoNewPrivileges = true;
      ProtectSystem = "strict";
      ProtectHome = true;
      PrivateTmp = true;
      PrivateDevices = true;
      ProtectKernelTunables = true;
      ProtectKernelModules = true;
      ProtectControlGroups = true;
      RestrictSUIDSGID = true;
      CapabilityBoundingSet = "";
    };
  };
in
{
  users.users.fetih = {
    isSystemUser = true;
    group = "fetih";
  };
  users.groups.fetih = { };
  systemd.tmpfiles.rules = [
    # Root's and sticky: root runs what is in secrets/, so the services may not replace it.
    "d ${state} 1770 root fetih"
    "d ${state}/secrets 0700 root root"
  ];
  networking.firewall.allowedTCPPorts = [ 5816 ];
  environment.systemPackages = [
    backup
    backupLog
    restore
    server
  ];

  systemd.services.fetih-server = lib.recursiveUpdate service {
    description = "Fetih Online game server";
    # Players are told, and have a minute; heroes are saved as it stops.
    serviceConfig.ExecStart = "${lib.getExe' server "server"} --db ${db} --cert /var/lib/acme/${host}";
    serviceConfig.TimeoutStopSec = 120;
    serviceConfig.OOMScoreAdjust = -500;
    # A connection waiting to log in takes 3, a player 4.
    serviceConfig.LimitNOFILE = 65536;
  };

  systemd.services.fetih-web = lib.recursiveUpdate service {
    description = "Fetih Online website";
    serviceConfig.ExecStart = "${lib.getExe' web "web"} --db ${db} --root ${site}/web --sheet ${sheet} --socket wss://${host}:5816 --url https://fetihoyun.com";
    serviceConfig.EnvironmentFile = "-${state}/secrets/mail.env";
    serviceConfig.MemoryMax = "300M";
    # Else it is away for the minute that the game server takes to stop, and the game needs its files.
    stopIfChanged = false;
    # It ends itself when out of files, as many visitors can make it.
    serviceConfig.LimitNOFILE = 65536;
    unitConfig.StartLimitIntervalSec = 0;
    # The game goes first.
    serviceConfig.CPUWeight = 20;
  };

  # For browsers, which play at the game server itself. It sees when this is renewed.
  security.acme = {
    acceptTerms = true;
    defaults.email = "gm@fetihoyun.com";
    certs.${host} = {
      dnsProvider = "cloudflare";
      environmentFile = "${state}/secrets/acme.env";
      group = "fetih";
    };
  };

  systemd.services.fetih-tunnel = {
    description = "Cloudflare Tunnel to the website";
    wantedBy = [ "multi-user.target" ];
    after = [ "network-online.target" ];
    wants = [ "network-online.target" ];
    unitConfig.ConditionPathExists = "${state}/secrets/tunnel.env";
    serviceConfig = {
      EnvironmentFile = "${state}/secrets/tunnel.env";
      ExecStart = "${lib.getExe pkgs.cloudflared} tunnel --no-autoupdate run";
      DynamicUser = true;
      Restart = "always";
      RestartSec = 5;
    };
  };

  systemd.services.fetih-backup = {
    description = "Copy of the database to R2";
    unitConfig.ConditionPathExists = "${state}/secrets/backup.env";
    after = [ "network-online.target" ];
    wants = [ "network-online.target" ];
    serviceConfig = {
      Type = "oneshot";
      EnvironmentFile = "${state}/secrets/backup.env";
      ExecStart = lib.getExe backup;
      PrivateTmp = true;
    };
  };
  systemd.services.fetih-backup-log = {
    description = "Copy of the log to R2";
    unitConfig.ConditionPathExists = [
      "${state}/secrets/backup.env"
      log
    ];
    after = [ "network-online.target" ];
    wants = [ "network-online.target" ];
    serviceConfig = {
      Type = "oneshot";
      EnvironmentFile = "${state}/secrets/backup.env";
      ExecStart = lib.getExe backupLog;
      # The game goes first.
      CPUWeight = 10;
      IOWeight = 10;
    };
  };
  systemd.timers.fetih-backup-log = {
    wantedBy = [ "timers.target" ];
    # Early morning in Istanbul.
    timerConfig.OnCalendar = "03:20 UTC";
    timerConfig.Persistent = true;
  };
  systemd.timers.fetih-backup = {
    wantedBy = [ "timers.target" ];
    timerConfig.OnCalendar = "hourly";
    timerConfig.Persistent = true;
  };
}
