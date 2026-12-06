{
  description = "Instruction counter";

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
          ./nix/dev/devshell.nix
          ./nix/dev/formatter.nix
          ./nix/dev/systems.nix
          ./nix/dev/toolchain.nix
          ./nix/dev/wild.nix
          ./nix/dev/cargo-nix.nix
          ./nix/dev/cargo-workspace.nix
          ./nix/dev/sources.nix
          ./nix/packages/addon.nix
          ./nix/packages/npm-dist.nix
          ./nix/packages/npm-package.nix
          ./nix/packages/test-pmu.nix
          ./nix/checks/cargo.nix
          ./nix/checks/linkage.nix
        ];
      }
    );
}
