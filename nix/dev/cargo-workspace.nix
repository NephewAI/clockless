{ lib, ... }:
let
  workspace = import ../lib/read-cargo-workspace.nix ../../Cargo.toml;
in
{
  options.cargoWorkspace = {
    name = lib.mkOption {
      type = lib.types.str;
      readOnly = true;
      default = workspace.name;
      description = "Package name, from `workspace.metadata.name` in the root Cargo.toml.";
    };

    version = lib.mkOption {
      type = lib.types.str;
      readOnly = true;
      default = workspace.version;
      description = "Package version, from `workspace.package.version` in the root Cargo.toml.";
    };
  };
}
