{ inputs, ... }:
{
  imports = [ inputs.treefmt-nix.flakeModule ];

  perSystem =
    {
      config,
      lib,
      pkgs,
      ...
    }:
    {
      treefmt = {
        projectRootFile = "flake.nix";
        settings.global.excludes = [ "Cargo.nix" ];

        programs = {
          deadnix.enable = true;
          nixf-diagnose.enable = true;
          nixfmt.enable = true;
          oxfmt.enable = true;
          rustfmt.enable = true;
          statix.enable = true;
        };

        settings.formatter.oxlint = {
          command = lib.getExe pkgs.oxlint;
          options = [
            "--fix"
            "--no-error-on-unmatched-pattern"
          ];
          inherit (config.treefmt.programs.oxfmt) includes;
        };
      };
    };
}
