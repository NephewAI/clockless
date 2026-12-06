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
      # The main npm package, installed with `npm pack`; `npm test` runs the tests that need no PMU.
      packages.npm-package = pkgs.stdenvNoCC.mkDerivation {
        pname = cargoWorkspace.name;
        inherit (cargoWorkspace) version;
        src = source.javascript;
        strictDeps = true;

        nativeBuildInputs = [
          pkgs.jq
          pkgs.nodejs_24
        ];

        env = {
          IC_ADDON_PATH = "${config.packages.addon-x64}/${cargoWorkspace.name}.linux-x64-gnu.node";
          IC_SPIN_PATH = lib.getExe' config.packages.spin "spin";
          IC_SKIP_PMU = "1";
        };

        # Every package.json, and the optional dependencies, must match Cargo.toml's version.
        postPatch = ''
          jq --arg version "$version" '
            if .version == $version and all(.optionalDependencies // {} | .[]; . == $version)
            then empty
            else error("\(input_filename) does not match version \($version) from Cargo.toml")
            end
          ' package.json npm/*/package.json
          export HOME=$TMPDIR
        '';

        dontBuild = true;

        doCheck = true;
        checkPhase = ''
          runHook preCheck
          npm test
          runHook postCheck
        '';

        installPhase = ''
          runHook preInstall
          mkdir -p $out
          npm pack --silent --pack-destination "$TMPDIR"
          tar -xzf "$TMPDIR"/*.tgz -C $out --strip-components=1
          runHook postInstall
        '';
      };

      checks.npm-package = config.packages.npm-package;
    };
}
