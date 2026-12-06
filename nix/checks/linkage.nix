{ config, ... }:
let
  inherit (config) cargoWorkspace;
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
      linkage = pkgs.writeShellApplication {
        name = "linkage";
        runtimeInputs = [
          pkgs.binutils
          pkgs.gum
          pkgs.patchelf
        ];
        text = builtins.readFile ./linkage.sh;
      };
    in
    {
      packages.linkage = linkage;

      checks.linkage =
        pkgs.runCommand "${cargoWorkspace.name}-linkage-${cargoWorkspace.version}"
          {
            # gum would drop its colours with no terminal attached.
            env.CLICOLOR_FORCE = "1";
          }
          ''
            ${lib.getExe linkage} 2.34 \
              ${config.packages.addon-x64}/${cargoWorkspace.name}.linux-x64-gnu.node \
              ${config.packages.addon-arm64}/${cargoWorkspace.name}.linux-arm64-gnu.node
            touch $out
          '';
    };
}
