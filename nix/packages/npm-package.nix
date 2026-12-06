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
      source = import ./source.nix { inherit lib; };
    in
    {
      # The main npm package; its checkPhase runs the Node tests that need no PMU.
      packages.npm-package = pkgs.stdenvNoCC.mkDerivation {
        pname = cargoWorkspace.name;
        inherit (cargoWorkspace) version;
        src = source.javascript;

        nativeBuildInputs = [ pkgs.jq ];
        nativeCheckInputs = [ pkgs.nodejs_24 ];

        postPatch = ''
          for manifest in package.json npm/*/package.json; do
            jq -e --arg version "$version" '.version == $version' "$manifest" > /dev/null ||
              { echo "$manifest is not at version $version from Cargo.toml"; exit 1; }
          done
          jq -e --arg version "$version" '[.optionalDependencies[]] | all(. == $version)' package.json > /dev/null ||
            { echo "optionalDependencies in package.json are not at version $version"; exit 1; }
        '';

        dontBuild = true;
        doCheck = true;

        env = {
          IC_ADDON_PATH = "${config.packages.addon-x64}/${cargoWorkspace.name}.linux-x64-gnu.node";
          IC_SPIN_PATH = lib.getExe' config.packages.spin "spin";
          IC_SKIP_PMU = "1";
        };

        checkPhase = ''
          runHook preCheck
          node --test test/*.test.mjs
          runHook postCheck
        '';

        installPhase = ''
          runHook preInstall
          mkdir -p $out
          cp index.js index.d.ts package.json README.md LICENSE $out/
          runHook postInstall
        '';
      };

      checks.npm-package = config.packages.npm-package;
    };
}
