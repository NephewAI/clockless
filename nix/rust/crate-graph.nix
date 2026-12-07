{
  perSystem =
    {
      config,
      lib,
      pkgs,
      rustToolchain,
      ...
    }:
    let
      buildRustCrateForPkgs =
        cratePkgs:
        cratePkgs.buildRustCrate.override {
          rustc = rustToolchain;
          cargo = rustToolchain;
        };

      importCargoNix =
        {
          targetPkgs,
          cargoProfile ? "release",
        }:
        import ../../Cargo.nix {
          pkgs = targetPkgs;
          inherit buildRustCrateForPkgs cargoProfile;
          applyCargoProfiles = true;
          crateConfig = {
            nativeBuildInputs = [ (config.wildHook targetPkgs) ];
          }
          // lib.optionalAttrs (cargoProfile == "profiling") { dontStrip = true; };
        };
    in
    {
      _module.args = {
        cargoNix = importCargoNix { targetPkgs = pkgs; };
        cargoNixArm64 = importCargoNix { targetPkgs = pkgs.pkgsCross.aarch64-multiplatform; };
        cargoNixProfiling = importCargoNix {
          targetPkgs = pkgs;
          cargoProfile = "profiling";
        };
      };
    };
}
