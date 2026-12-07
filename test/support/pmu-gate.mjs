// Loads the package and decides whether PMU-backed tests run here, by trying to open a counter.
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);

export const counterApi = require("../../index.js");

const openFailure = findOpenFailure();

if (process.env.CLOCKLESS_REQUIRE_PMU === "1" && openFailure) {
  throw new Error(`CLOCKLESS_REQUIRE_PMU=1 but a counter won't open: ${openFailure}`);
}

/** `test()` options that skip when no counter can be opened here. */
export const needsPmu = {
  skip:
    process.env.CLOCKLESS_SKIP_PMU === "1"
      ? "CLOCKLESS_SKIP_PMU=1"
      : openFailure
        ? `no counter: ${openFailure}`
        : false,
};

function findOpenFailure() {
  try {
    counterApi.openCounter({ scope: "thread" }).close();
    return undefined;
  } catch (error) {
    return error.message;
  }
}
