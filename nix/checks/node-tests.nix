{
  perSystem =
    {
      config,
      lib,
      pkgs,
      ...
    }:
    let
      source = import ../packages/source.nix { inherit lib; };
    in
    {
      checks.node-tests =
        pkgs.runCommand "instruction-counter-node-tests"
          {
            nativeBuildInputs = [ pkgs.nodejs_24 ];
            IC_ADDON_PATH = "${config.packages.addon-x64}/instruction-counter.linux-x64-gnu.node";
            IC_SPIN_PATH = "${config.packages.spin}/bin/spin";
            IC_SKIP_PMU = "1";
          }
          ''
            cd ${source.javascript}
            node --test test/*.test.mjs
            touch $out
          '';
    };
}
