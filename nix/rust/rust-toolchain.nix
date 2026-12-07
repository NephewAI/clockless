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
      nightlyToolchain = fenix.combine [
        fenix.latest.cargo
        fenix.latest.rustc
        fenix.latest.rust-src
        fenix.latest.miri
        fenix.latest.llvm-tools
      ];
    in
    {
      packages.rust-nightly = nightlyToolchain;

      _module.args = {
        inherit rustToolchain nightlyToolchain;
        rustPlatform = pkgs.makeRustPlatform {
          cargo = rustToolchain;
          rustc = rustToolchain;
        };
      };
    };
}
