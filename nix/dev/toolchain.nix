{
  perSystem =
    { inputs', pkgs, ... }:
    let
      fenix = inputs'.fenix.packages;
      rustToolchain = fenix.combine [
        fenix.stable.cargo
        fenix.stable.rustc
        fenix.stable.clippy
        fenix.stable.rustfmt
        fenix.stable.rust-src
        fenix.targets.aarch64-unknown-linux-gnu.stable.rust-std
      ];
    in
    {
      _module.args = {
        inherit rustToolchain;
        rustPlatform = pkgs.makeRustPlatform {
          cargo = rustToolchain;
          rustc = rustToolchain;
        };
      };
    };
}
