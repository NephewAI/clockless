{
  perSystem =
    {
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
