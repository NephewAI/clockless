// The package under test, loaded once for every test file.
import { createRequire } from "node:module";

export const counterApi = createRequire(import.meta.url)("../../index.js");
