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
      pkgs,
      ...
    }:
    let
      source = import ./source.nix { inherit lib; };
      coreTests = cargoNix.workspaceMembers.instruction-counter-core.buildTests;
    in
    {
      packages = {
        core-tests = coreTests;

        test-pmu = pkgs.writeShellApplication {
          name = "test-pmu";
          runtimeInputs = [ pkgs.nodejs_24 ];
          text = ''
            export IC_ADDON_PATH=${config.packages.addon-x64}/${cargoWorkspace.name}.linux-x64-gnu.node
            export IC_SPIN_PATH=${config.packages.spin}/bin/spin
            export IC_REQUIRE_PMU=1
            for suite in ${coreTests}/tests/*; do
              "$suite" --include-ignored
            done
            cd ${source.javascript}
            node --test test/*.test.mjs
          '';
        };
      };

      apps.test-pmu = {
        type = "app";
        program = lib.getExe config.packages.test-pmu;
        meta.description = "Run every test, including the PMU-backed ones, on this machine";
      };
    };
}
