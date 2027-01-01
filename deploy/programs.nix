# The programs, each built from the crates it uses alone: a change to the client doesn't
# restart the game.
{
  lib,
  rustPlatform,
  wasm-bindgen-cli_0_2_130,
  lld,
}:
let
  fs = lib.fileset;
  program =
    name: crates: more:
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
              # The website reads its texts as it starts.
              (fs.difference ../data (fs.fileFilter (file: file.name == "web.toml") ../data/lang))
              (fs.fileFilter (file: file.name == "Cargo.toml") ../crates)
            ]
            ++ map (crate: ../crates + "/${crate}") crates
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
  server = program "server" [ "server" "store" "data" "rules" "net" "tq" ] { };
  web = program "web" [ "web" "store" "data" "rules" "net" "tq" ] { };
  # What draws heroes' pages in a browser, and the game for one, as crates/sheet/build.sh makes them.
  sheet = program "sheet" [ "sheet" "play" "client" "data" "rules" "net" "tq" ] {
    nativeBuildInputs = [
      wasm-bindgen-cli_0_2_130
      lld
    ];
    env.CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_LINKER = "wasm-ld";
    # Figures take 5% less time and the download is 8% smaller, for a third more to build.
    env.CARGO_PROFILE_RELEASE_CODEGEN_UNITS = "1";
    buildPhase = ''
      cargo build --release --offline --target wasm32-unknown-unknown -p sheet
      RUSTFLAGS=-Ctarget-feature=+simd128 \
        cargo build --release --offline --target wasm32-unknown-unknown -p play
    '';
    installPhase = ''
      for name in sheet play; do
        wasm-bindgen --target web --no-typescript --out-dir $out \
          target/wasm32-unknown-unknown/release/$name.wasm
      done
    '';
  };
}
