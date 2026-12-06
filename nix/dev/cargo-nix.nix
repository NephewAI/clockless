{
  perSystem =
    {
      config,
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
        targetPkgs:
        import ../../Cargo.nix {
          pkgs = targetPkgs;
          inherit buildRustCrateForPkgs;
          applyCargoProfiles = true;
          crateConfig.nativeBuildInputs = [ (config.wildHook targetPkgs) ];
        };
    in
    {
      _module.args = {
        cargoNix = importCargoNix pkgs;
        cargoNixArm64 = importCargoNix pkgs.pkgsCross.aarch64-multiplatform;
      };
    };
}
