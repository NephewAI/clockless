{ config, inputs, ... }:
let
  inherit (config) cargoWorkspace;
in
{
  perSystem =
    {
      lib,
      pkgs,
      system,
      rustToolchain,
      ...
    }:
    let
      source = import ../packages/source.nix { inherit lib; };

      generatedCargoNix = inputs.crate2nix.tools.${system}.generatedCargoNix {
        inherit (cargoWorkspace) name;
        src = source.rust;
      };

      # crate2nix passes host pkgs for crates and buildPackages for proc-macros; both use our toolchain.
      buildRustCrateForPkgs =
        cratePkgs:
        cratePkgs.buildRustCrate.override {
          rustc = rustToolchain;
          cargo = rustToolchain;
        };

      importCargoNix =
        targetPkgs:
        import generatedCargoNix {
          pkgs = targetPkgs;
          inherit buildRustCrateForPkgs;
          applyCargoProfiles = true;
        };
    in
    {
      _module.args = {
        cargoNix = importCargoNix pkgs;
        cargoNixArm64 = importCargoNix pkgs.pkgsCross.aarch64-multiplatform;
      };
    };
}
