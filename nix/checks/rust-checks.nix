{ config, ... }:
let
  inherit (config) cargoWorkspace sources;
in
{
  perSystem =
    {
      cargoNix,
      config,
      pkgs,
      rustPlatform,
      ...
    }:
    {
      checks = {
        core-tests = cargoNix.workspaceMembers.instruction-counter-core.build.override {
          runTests = true;
        };

        clippy = rustPlatform.buildRustPackage {
          pname = "${cargoWorkspace.name}-clippy";
          inherit (cargoWorkspace) version;
          src = sources.rust;
          cargoLock.lockFile = ../../Cargo.lock;
          nativeBuildInputs = [ (config.wildHook pkgs) ];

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
