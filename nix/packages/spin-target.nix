{
  perSystem =
    { cargoNix, ... }:
    {
      packages.spin-target = cargoNix.workspaceMembers.instruction-counter-core.build;
    };
}
