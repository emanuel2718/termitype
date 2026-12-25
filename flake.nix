{
  description = "Terminal typing test inspired by a certain typing test you might know";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    crane.url = "github:ipetkov/crane";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      crane,
      rust-overlay,
    }:
    let
      inherit (nixpkgs) lib;

      systems = [
        "aarch64-darwin"
        "aarch64-linux"
        "x86_64-linux"
      ];

      forAllSystems =
        f:
        lib.genAttrs systems (
          system:
          f (
            import nixpkgs {
              inherit system;
              overlays = [ rust-overlay.overlays.default ];
            }
          )
        );

      # `rust-toolchain.toml` is the only place the compiler version is written down:
      # rustup, CI and Nix all read it.
      toolchainFor = pkgs: pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;

      termitypeFor =
        pkgs:
        pkgs.callPackage ./nix/package.nix {
          craneLib = (crane.mkLib pkgs).overrideToolchain toolchainFor;
        };
    in
    {
      packages = forAllSystems (pkgs: rec {
        termitype = (termitypeFor pkgs).package;
        default = termitype;
      });

      # `nix flake check` runs the same gates as CI, sharing one build of the dependencies.
      checks = forAllSystems (pkgs: (termitypeFor pkgs).checks);

      devShells = forAllSystems (pkgs: {
        default = pkgs.mkShell {
          packages = [
            ((toolchainFor pkgs).override {
              extensions = [
                "clippy"
                "rust-analyzer"
                "rust-src"
                "rustfmt"
              ];
            })
            pkgs.cargo-audit
            pkgs.cargo-bloat
            pkgs.hyperfine
          ];
        };
      });

      overlays.default = final: _prev: {
        termitype = self.packages.${final.stdenv.hostPlatform.system}.default;
      };

      formatter = forAllSystems (pkgs: pkgs.nixfmt-tree);
    };
}
