{
  description = "clockless: count retired instructions instead of timing with a clock";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

    systems.url = "github:nix-systems/triplet";

    flake-parts = {
      url = "github:hercules-ci/flake-parts";
      inputs.nixpkgs-lib.follows = "nixpkgs";
    };

    treefmt-nix = {
      url = "github:numtide/treefmt-nix";
      inputs.nixpkgs.follows = "nixpkgs";
    };

    fenix = {
      url = "github:nix-community/fenix";
      inputs.nixpkgs.follows = "nixpkgs";
    };

    crate2nix.url = "github:nix-community/crate2nix";
  };

  outputs =
    inputs:
    inputs.flake-parts.lib.mkFlake { inherit inputs; } (
      { ... }:
      {
        imports = [
          ./nix/project/supported-systems.nix
          ./nix/project/workspace-metadata.nix
          ./nix/project/source-filesets.nix
          ./nix/rust/rust-toolchain.nix
          ./nix/rust/wild-linker.nix
          ./nix/rust/crate-graph.nix
          ./nix/dev/dev-shell.nix
          ./nix/dev/formatter.nix
          ./nix/packages/native-addons.nix
          ./nix/packages/spin-target.nix
          ./nix/packages/npm-package.nix
          ./nix/packages/npm-dist.nix
          ./nix/packages/pmu-test-runner.nix
          ./nix/packages/hot-path-bench.nix
          ./nix/packages/unsafe-checks.nix
          ./nix/checks/rust-checks.nix
          ./nix/checks/linkage-check.nix
        ];
      }
    );
}
