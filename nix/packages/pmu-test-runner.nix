{ config, ... }:
let
  inherit (config) cargoWorkspace sources;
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
      coreTests = cargoNix.workspaceMembers.clockless-core.buildTests;
    in
    {
      packages = {
        core-tests = coreTests;

        test-pmu = pkgs.writeShellApplication {
          name = "test-pmu";
          runtimeInputs = [ pkgs.nodejs_24 ];
          text = ''
            export CLOCKLESS_ADDON_PATH=${config.packages.addon-x64}/${cargoWorkspace.name}.linux-x64-gnu.node
            export CLOCKLESS_SPIN_TARGET_PATH=${config.packages.spin-target}/bin/spin-target
            export CLOCKLESS_REQUIRE_PMU=1
            for suite in ${coreTests}/tests/*; do
              "$suite" --include-ignored
            done
            cd ${sources.javascript}
            npm test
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
