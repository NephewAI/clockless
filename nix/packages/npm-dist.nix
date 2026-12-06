{
  perSystem =
    { config, pkgs, ... }:
    {
      packages.default = pkgs.runCommand "instruction-counter-npm-dist" { } ''
        mkdir -p $out/instruction-counter
        cp ${../../index.js} $out/instruction-counter/index.js
        cp ${../../index.d.ts} $out/instruction-counter/index.d.ts
        cp ${../../package.json} $out/instruction-counter/package.json
        cp ${../../README.md} $out/instruction-counter/README.md
        cp ${../../LICENSE} $out/instruction-counter/LICENSE

        for arch in x64 arm64; do
          mkdir -p $out/instruction-counter-linux-$arch-gnu
          cp ${../../LICENSE} $out/instruction-counter-linux-$arch-gnu/LICENSE
        done
        cp ${../../npm/linux-x64-gnu/package.json} $out/instruction-counter-linux-x64-gnu/package.json
        cp ${../../npm/linux-arm64-gnu/package.json} $out/instruction-counter-linux-arm64-gnu/package.json
        cp ${config.packages.addon-x64}/*.node $out/instruction-counter-linux-x64-gnu/
        cp ${config.packages.addon-arm64}/*.node $out/instruction-counter-linux-arm64-gnu/
      '';
    };
}
