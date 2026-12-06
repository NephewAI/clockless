{ flake-parts-lib, lib, ... }:
{
  options.perSystem = flake-parts-lib.mkPerSystemOption {
    options.wildHook = lib.mkOption {
      type = lib.types.functionTo lib.types.package;
      description = "Given a package set, a setup hook that makes its C compiler, and so rustc, link with wild.";
    };
  };

  config.perSystem = {
    wildHook =
      targetPkgs:
      targetPkgs.buildPackages.makeSetupHook
        {
          name = "wild-hook";
          propagatedBuildInputs = [ targetPkgs.buildPackages.wild ];
        }
        (
          targetPkgs.buildPackages.writeText "wild-hook.sh" ''export NIX_CFLAGS_LINK="''${NIX_CFLAGS_LINK:-} -fuse-ld=wild"''
        );
  };
}
