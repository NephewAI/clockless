{ lib, ... }:
{
  options.sources = {
    rust = lib.mkOption {
      type = lib.types.pathInStore;
      readOnly = true;
      description = "The Cargo workspace.";
      default = lib.fileset.toSource {
        root = ../..;
        fileset = lib.fileset.unions [
          ../../Cargo.toml
          ../../Cargo.lock
          ../../crates
        ];
      };
    };

    benchmark = lib.mkOption {
      type = lib.types.pathInStore;
      readOnly = true;
      description = "The hot path benchmark and the package it loads.";
      default = lib.fileset.toSource {
        root = ../..;
        fileset = lib.fileset.unions [
          ../../index.js
          ../../bench
        ];
      };
    };

    javascript = lib.mkOption {
      type = lib.types.pathInStore;
      readOnly = true;
      description = "The npm packages and their tests.";
      default = lib.fileset.toSource {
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
    };
  };
}
