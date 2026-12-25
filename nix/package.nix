{ lib, craneLib }:
let
  root = ../.;

  # Only what the build reads. Editing the README or CI must not rebuild anything.
  src = lib.fileset.toSource {
    inherit root;
    fileset = lib.fileset.unions [
      ../.cargo
      ../Cargo.lock
      ../Cargo.toml
      ../assets/ascii
      ../assets/languages
      ../assets/themes
      ../benches
      ../bin
      ../build.rs
      ../src
      ../tests
    ];
  };

  commonArgs = {
    inherit src;
    inherit (craneLib.crateNameFromCargoToml { cargoToml = ../Cargo.toml; }) pname version;
    strictDeps = true;
  };

  cargoArtifacts = craneLib.buildDepsOnly commonArgs;
  withDeps = commonArgs // {
    inherit cargoArtifacts;
  };

  package = craneLib.buildPackage (
    withDeps
    // {
      # The other binaries are development tools.
      cargoExtraArgs = "--locked --bin termitype";
      # Tests are their own check.
      doCheck = false;

      meta = {
        description = "Terminal typing test inspired by Monkeytype";
        homepage = "https://github.com/emanuel2718/termitype";
        license = lib.licenses.gpl3Only;
        mainProgram = "termitype";
        platforms = lib.platforms.unix;
      };
    }
  );
in
{
  inherit package;

  checks = {
    inherit package;
    clippy = craneLib.cargoClippy (
      withDeps // { cargoClippyExtraArgs = "--all-targets -- --deny warnings"; }
    );
    fmt = craneLib.cargoFmt { inherit (commonArgs) src pname version; };
    test = craneLib.cargoTest withDeps;
  };
}
