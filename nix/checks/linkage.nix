{
  perSystem =
    { config, pkgs, ... }:
    let
      linkage = pkgs.writeShellApplication {
        name = "linkage";
        runtimeInputs = [
          pkgs.binutils
          pkgs.patchelf
        ];
        text = builtins.readFile ./linkage.sh;
      };
    in
    {
      checks.linkage = pkgs.runCommand "instruction-counter-linkage" { } ''
        ${pkgs.lib.getExe linkage} 2.34 \
          ${config.packages.addon-x64}/instruction-counter.linux-x64-gnu.node \
          ${config.packages.addon-arm64}/instruction-counter.linux-arm64-gnu.node
        touch $out
      '';
    };
}
