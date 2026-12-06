{ config, ... }:
let
  inherit (config) cargoWorkspace;
in
{
  perSystem =
    { config, pkgs, ... }:
    let
      inherit (cargoWorkspace) name;
    in
    {
      packages.default = pkgs.runCommand "${name}-npm-dist-${cargoWorkspace.version}" { } ''
        mkdir -p $out
        cp -r ${config.packages.npm-package} $out/${name}

        for arch in x64 arm64; do
          mkdir -p $out/${name}-linux-$arch-gnu
          cp ${../../LICENSE} $out/${name}-linux-$arch-gnu/LICENSE
          cp ${../../npm}/linux-$arch-gnu/package.json $out/${name}-linux-$arch-gnu/package.json
        done
        cp ${config.packages.addon-x64}/*.node $out/${name}-linux-x64-gnu/
        cp ${config.packages.addon-arm64}/*.node $out/${name}-linux-arm64-gnu/
      '';
    };
}
