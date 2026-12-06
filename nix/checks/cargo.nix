{ config, ... }:
let
  inherit (config) cargoWorkspace;
in
{
  perSystem =
    {
      cargoNix,
      config,
      lib,
      rustPlatform,
      ...
    }:
    let
      source = import ../packages/source.nix { inherit lib; };
    in
    {
      checks = {
        core-tests = cargoNix.workspaceMembers.instruction-counter-core.build.override {
          runTests = true;
        };

        clippy = rustPlatform.buildRustPackage {
          pname = "${cargoWorkspace.name}-clippy";
          inherit (cargoWorkspace) version;
          src = source.rust;
          cargoLock.lockFile = ../../Cargo.lock;
          nativeBuildInputs = [ config.wildHook ];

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
