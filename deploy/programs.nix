# The two programs, each built from the crates it uses alone: a change to the client doesn't
# restart the game.
{
  lib,
  rustPlatform,
  pkg-config,
  alsa-lib,
}:
let
  fs = lib.fileset;
  program =
    name: crates: extra: more:
    rustPlatform.buildRustPackage (
      {
        pname = name;
        version = "0";
        src = fs.toSource {
          root = ../.;
          fileset = fs.unions (
            [
              ../Cargo.toml
              ../Cargo.lock
              ../data
              (fs.fileFilter (file: file.name == "Cargo.toml") ../crates)
            ]
            ++ map (crate: ../crates + "/${crate}") crates
            ++ extra
          );
        };
        # Cargo wants every member of the workspace to have something to build.
        postPatch = ''
          for crate in crates/*; do
            [ -e "$crate/src" ] || { mkdir "$crate/src"; touch "$crate/src/lib.rs"; }
          done
        '';
        cargoLock.lockFile = ../Cargo.lock;
        cargoBuildFlags = [
          "-p"
          name
          "--bin"
          name
        ];
        # They need the pack.
        doCheck = false;
        # rusqlite brings its own SQLite.
        dontCargoUseSystemLibs = true;
      }
      // more
    );
in
{
  server = program "server" [ "server" "store" "data" "rules" "net" "tq" ] [ ] { };
  web =
    program "web"
      [ "web" "client" "store" "data" "rules" "net" "tq" ]
      [ ../web ]
      {
        nativeBuildInputs = [ pkg-config ];
        buildInputs = [ alsa-lib ];
      };
}
