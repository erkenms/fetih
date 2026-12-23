#!/usr/bin/env bash
# Erases a new machine and puts our NixOS on it: deploy/install.sh root@HOST. First set its
# disk, network and keys in machine.nix. Then run deploy.sh.
set -euo pipefail
host=$1
cd "$(dirname "$0")/.."
disk=$(sed -n 's/.*grub.device = "\(.*\)";/\1/p' deploy/machine.nix)
image=https://github.com/nix-community/nixos-images/releases/download/nixos-26.11/nixos-kexec-installer-noninteractive-x86_64-linux.tar.gz

on() { ssh -o BatchMode=yes -o ConnectTimeout=10 "$host" "$@"; }

if [ "$(on hostname </dev/null)" != nixos-installer ]; then
  read -rp "Erase $disk of $host? Type yes: " answer
  [ "$answer" = yes ]
  on "mkdir -p /root/installer && curl -fsSL $image | tar -xz -C /root/installer && /root/installer/kexec/run"
  sleep 20
  until [ "$(on hostname 2>/dev/null)" = nixos-installer ]; do sleep 5; done
fi

# Even reading the configuration needs more memory than a small machine has: the swap comes first.
on "set -e
  umount -R /mnt 2>/dev/null || true
  swapoff -a
  vgchange -an >/dev/null 2>&1 || true
  wipefs -af $disk
  sfdisk $disk <<'PARTS'
label: gpt
size=1M, type=21686148-6449-6E6F-744E-656564454649
size=4G, type=swap
type=linux
PARTS
  udevadm settle
  mkswap -L swap ${disk}2
  swapon ${disk}2
  mkfs.ext4 -qF -L nixos ${disk}3
  udevadm settle
  mount ${disk}3 /mnt
  mkdir -p /mnt/etc/ssh /mnt/root/fetih
  cp -p /etc/ssh/ssh_host_* /mnt/etc/ssh/"
git ls-files -co --exclude-standard flake.nix flake.lock deploy |
  tar --no-xattrs -cz -T - | on "tar -xz --no-same-owner -C /mnt/root/fetih"
on "nixos-install --no-root-passwd --no-channel-copy --flake path:/mnt/root/fetih#base"
on "nohup sh -c 'sleep 2; reboot' >/dev/null 2>&1 &"
