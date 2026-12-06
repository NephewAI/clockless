# Reads the package name and version from a workspace Cargo.toml.
manifestPath:
let
  manifest = fromTOML (builtins.readFile manifestPath);
in
{
  inherit (manifest.workspace.metadata) name;
  inherit (manifest.workspace.package) version;
}
