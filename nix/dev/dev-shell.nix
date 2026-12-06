{
  perSystem =
    {
      config,
      inputs',
      pkgs,
      rustToolchain,
      ...
    }:
    {
      devShells.default = pkgs.mkShell {
        packages = [
          rustToolchain
          inputs'.fenix.packages.stable.rust-analyzer
          inputs'.crate2nix.packages.default
          (config.wildHook pkgs)
        ]
        ++ (with pkgs; [
          binutils
          git
          jq
          nodejs_24
          ripgrep
        ]);
      };
    };
}
