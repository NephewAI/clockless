{ lib, ... }:
let
  manifest = fromTOML (builtins.readFile ../../Cargo.toml);
in
{
  options.cargoWorkspace = {
    name = lib.mkOption {
      type = lib.types.str;
      readOnly = true;
      default = manifest.workspace.metadata.name;
      description = "Package name, from `workspace.metadata.name` in the root Cargo.toml.";
    };

    version = lib.mkOption {
      type = lib.types.str;
      readOnly = true;
      default = manifest.workspace.package.version;
      description = "Package version, from `workspace.package.version` in the root Cargo.toml.";
    };
  };
}
