{ lib }:
{
  rust = lib.fileset.toSource {
    root = ../..;
    fileset = lib.fileset.unions [
      ../../Cargo.toml
      ../../Cargo.lock
      ../../crates
    ];
  };

  javascript = lib.fileset.toSource {
    root = ../..;
    fileset = lib.fileset.unions [
      ../../index.js
      ../../index.d.ts
      ../../package.json
      ../../README.md
      ../../LICENSE
      ../../npm
      ../../test
    ];
  };
}
