# The game server, the website and their backups. What isn't in this repo is in /var/lib/fetih:
#   fetih.db     accounts and heroes
#   pack/        `build/pack`, sent by deploy.sh
#   web-art/     `assets/game/web`, sent by deploy.sh
#   secrets/     backup.env: R2_ENDPOINT, R2_KEY_ID and R2_SECRET, for the backups' bucket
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
  bucket = "fetihoyun-backup";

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
  restore = pkgs.writeShellApplication {
    name = "fetih-restore";
    runtimeInputs = tools ++ [ pkgs.systemd ];
    text = ''
      # fetih-restore: names the backups. fetih-restore NAME: puts one in place of the database.
      set -a
      # shellcheck disable=SC1091
      [ -n "''${BACKUPS:-}" ] || . ${state}/secrets/backup.env
      set +a
      ${r2}
      if [ $# = 0 ]; then
        rclone lsf -R --files-only "$bucket" | sort
        exit
      fi
      dir=$(mktemp -d ${state}/restore.XXXXXX)
      trap 'rm -rf "$dir"' EXIT
      rclone copyto "$bucket/$1" "$dir/fetih.db.zst"
      zstd -q -d "$dir/fetih.db.zst"
      [ "$(sqlite3 "$dir/fetih.db" 'PRAGMA integrity_check')" = ok ]
      chown fetih:fetih "$dir/fetih.db"
      systemctl stop fetih-server fetih-web
      old=${state}/before-restore-$(date -u +%Y%m%dT%H%M%SZ)
      mkdir "$old"
      for file in ${db}*; do
        [ ! -e "$file" ] || mv "$file" "$old/"
      done
      mv "$dir/fetih.db" ${db}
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
    restore
    server
  ];

  systemd.services.fetih-server = lib.recursiveUpdate service {
    description = "Fetih Online game server";
    # Players are told, and have a minute; heroes are saved as it stops.
    serviceConfig.ExecStart = "${lib.getExe' server "server"} --db ${db}";
    serviceConfig.TimeoutStopSec = 120;
    serviceConfig.OOMScoreAdjust = -500;
    # A connection waiting to log in takes 3, a player 4.
    serviceConfig.LimitNOFILE = 65536;
  };

  systemd.services.fetih-web = lib.recursiveUpdate service {
    description = "Fetih Online website";
    serviceConfig.ExecStart = "${lib.getExe' web "web"} --db ${db} --root ${site}/web --sheet ${sheet} --bind 127.0.0.1:8081 --socket /play/socket";
    serviceConfig.MemoryMax = "300M";
    # It ends itself when out of files, as many visitors can make it.
    serviceConfig.LimitNOFILE = 65536;
    unitConfig.StartLimitIntervalSec = 0;
    # The game goes first.
    serviceConfig.CPUWeight = 20;
  };

  # The tunnel's one address: a browser that plays speaks to the game server, all else is the
  # website's. Both read the headers Cloudflare sent, so none is set but the host.
  services.nginx = {
    enable = true;
    # A player holds two for as long as they play; the 512 it has by itself are soon gone.
    eventsConfig = "worker_connections 8192;";
    appendConfig = "worker_rlimit_nofile 16384;";
    virtualHosts.fetih = {
      listen = [
        {
          addr = "127.0.0.1";
          port = 8080;
        }
      ];
      extraConfig = "proxy_set_header Host $http_host;";
      locations."/".proxyPass = "http://127.0.0.1:8081";
      locations."= /play/socket" = {
        proxyPass = "http://127.0.0.1:5816";
        # A location that sets a header takes none from above.
        extraConfig = ''
          # Not from other websites' pages.
          if ($http_origin != "https://$http_host") { return 403; }
          proxy_http_version 1.1;
          proxy_set_header Host $http_host;
          proxy_set_header Upgrade $http_upgrade;
          proxy_set_header Connection "upgrade";
          proxy_buffering off;
          proxy_read_timeout 1h;
        '';
      };
    };
  };

  # The website had nginx's port before.
  systemd.services.nginx.after = [ "fetih-web.service" ];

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
  systemd.timers.fetih-backup = {
    wantedBy = [ "timers.target" ];
    timerConfig.OnCalendar = "hourly";
    timerConfig.Persistent = true;
  };
}
