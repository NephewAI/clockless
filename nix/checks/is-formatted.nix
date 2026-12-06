{ inputs, ... }:
{
  perSystem =
    { config, ... }:
    {
      checks.is-formatted = config.treefmt.build.check inputs.self;
    };
}
