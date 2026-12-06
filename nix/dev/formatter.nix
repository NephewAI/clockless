{ inputs, ... }:
{
  imports = [ inputs.treefmt-nix.flakeModule ];

  perSystem = {
    treefmt = {
      projectRootFile = "flake.nix";
      settings.global.excludes = [ "Cargo.nix" ];

      programs = {
        biome = {
          enable = true;
          settings = {
            formatter = {
              indentStyle = "space";
              lineWidth = 100;
            };
            javascript.formatter.semicolons = "asNeeded";
          };
        };
        deadnix.enable = true;
        nixf-diagnose.enable = true;
        nixfmt.enable = true;
        rustfmt.enable = true;
        statix.enable = true;
      };
    };
  };
}
