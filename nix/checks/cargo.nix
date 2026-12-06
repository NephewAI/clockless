{ config, ... }:
let
  inherit (config) cargoWorkspace;
in
{
  perSystem =
    {
      cargoNix,
      lib,
      rustPlatform,
      ...
    }:
    let
      source = import ../packages/source.nix { inherit lib; };
    in
    {
      checks = {
        # PMU-backed tests are #[ignore]d here; `nix run .#test-pmu` runs them.
        core-tests = cargoNix.workspaceMembers.instruction-counter-core.build.override {
          runTests = true;
        };

        # crate2nix has no clippy support yet, so this one goes through cargo.
        clippy = rustPlatform.buildRustPackage {
          pname = "${cargoWorkspace.name}-clippy";
          inherit (cargoWorkspace) version;
          src = source.rust;
          cargoLock.lockFile = ../../Cargo.lock;

          buildPhase = ''
            runHook preBuild
            cargo clippy --offline --workspace --all-targets -- -D warnings
            runHook postBuild
          '';

          doCheck = false;
          installPhase = "mkdir -p $out";
        };
      };
    };
}
