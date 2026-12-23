# The machine: its disk, network and who may enter. A new one from another provider changes
# only what is here.
{ pkgs, ... }:
{
  # VMware, started by BIOS.
  virtualisation.vmware.guest = {
    enable = true;
    headless = true;
  };
  boot.initrd.availableKernelModules = [
    "vmw_pvscsi"
    "mptspi"
    "ahci"
    "ata_piix"
    "sd_mod"
  ];
  boot.loader.grub.enable = true;
  boot.loader.timeout = 2;
  boot.loader.grub.device = "/dev/sda";
  # Made by install.sh.
  fileSystems."/" = {
    device = "/dev/disk/by-label/nixos";
    fsType = "ext4";
  };
  swapDevices = [ { device = "/dev/disk/by-label/swap"; } ];

  networking.hostName = "fetih";
  networking.useDHCP = false;
  systemd.network = {
    enable = true;
    networks."10-wan" = {
      matchConfig.Name = "en*";
      address = [ "87.76.146.14/24" ];
      gateway = [ "87.76.146.1" ];
      dns = [
        "1.1.1.1"
        "8.8.8.8"
      ];
    };
  };

  services.openssh = {
    enable = true;
    settings.PasswordAuthentication = false;
    settings.KbdInteractiveAuthentication = false;
  };
  users.users.root.openssh.authorizedKeys.keys = [
    "sk-ecdsa-sha2-nistp256@openssh.com AAAAInNrLWVjZHNhLXNoYTItbmlzdHAyNTZAb3BlbnNzaC5jb20AAAAIbmlzdHAyNTYAAABBBNLbd0Fxb0VU7sTH2guz0ecB9dJ9D9/2+h7DAfYOmabgxZBnBuCubi6lCwTTVHHLkT7l2ZTZwlffVGQ7qq46cdAAAAAEc3NoOg=="
    # The "Publish" workflow, with the secret DEPLOY_KEY.
    "restrict ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIPU72OzwTazkUrDligIxifD0i0xfsV9ZN6ffyOsDfBC7 github-deploy"
  ];

  time.timeZone = "Europe/Istanbul";
  nix.settings.experimental-features = [
    "nix-command"
    "flakes"
  ];
  nix.gc = {
    automatic = true;
    dates = "weekly";
    options = "--delete-older-than 14d";
  };
  boot.loader.grub.configurationLimit = 10;
  environment.systemPackages = [
    pkgs.rsync
    pkgs.sqlite
  ];
  documentation.enable = false;
  system.stateVersion = "26.11";
}
