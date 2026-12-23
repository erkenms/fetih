{
  description = "The machine that runs Fetih Online's game server and website";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";

  outputs =
    { nixpkgs, ... }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
      programs = import ./deploy/programs.nix {
        inherit (pkgs)
          lib
          rustPlatform
          wasm-bindgen-cli_0_2_130
          lld
          ;
      };
    in
    {
      packages.${system} = programs;
      nixosConfigurations = {
        # The machine alone, for install.sh: nothing in it has to be compiled.
        base = nixpkgs.lib.nixosSystem {
          inherit system;
          modules = [ ./deploy/machine.nix ];
        };
        fetih = nixpkgs.lib.nixosSystem {
          inherit system;
          specialArgs = programs;
          modules = [
            ./deploy/machine.nix
            ./deploy/fetih.nix
          ];
        };
      };
    };
}
