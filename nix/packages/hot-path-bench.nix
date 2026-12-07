{ config, ... }:
let
  inherit (config) cargoWorkspace sources;
in
{
  perSystem =
    {
      config,
      lib,
      pkgs,
      ...
    }:
    let
      addonPath = addon: "${addon}/${cargoWorkspace.name}.linux-x64-gnu.node";
      benchPath = "${sources.benchmark}/bench/hot-path.mjs";
    in
    {
      packages = {
        bench-hot-path = pkgs.writeShellApplication {
          name = "bench-hot-path";
          runtimeInputs = [ pkgs.nodejs_24 ];
          text = ''
            export CLOCKLESS_ADDON_PATH=${addonPath config.packages.addon-x64}
            exec node ${benchPath} "$@"
          '';
        };

        profile-hot-path = pkgs.writeShellApplication {
          name = "profile-hot-path";
          runtimeInputs = [
            pkgs.gawk
            pkgs.gum
            pkgs.nodejs_24
            pkgs.perf
          ];
          text = ''
            export CLOCKLESS_ADDON_PATH=${addonPath config.packages.addon-x64-profiling}
            export HOT_PATH_BENCH=${benchPath}
          ''
          + builtins.readFile ./profile-hot-path.sh;
        };
      };

      apps = {
        bench-hot-path = {
          type = "app";
          program = lib.getExe config.packages.bench-hot-path;
          meta.description = "Time the per-test calls and count their user-space instructions";
        };

        profile-hot-path = {
          type = "app";
          program = lib.getExe config.packages.profile-hot-path;
          meta.description = "Profile one benchmark scenario with perf against a symbolized addon";
        };
      };
    };
}
