{ flake-parts-lib, lib, ... }:
{
  options.perSystem = flake-parts-lib.mkPerSystemOption {
    options.wildHook = lib.mkOption {
      type = lib.types.package;
      description = "Setup hook that makes the C compiler, and so rustc, link with wild.";
    };
  };

  config.perSystem =
    { pkgs, ... }:
    {
      wildHook = import ../lib/make-wild-hook.nix pkgs;
    };
}
