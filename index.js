const { join } = require("node:path");

const SUPPORTED_ARCHES = { x64: "x64", arm64: "arm64" };
// Codes for a malformed scope: napi's argument conversion errors, and the addon's own check.
const INVALID_SCOPE_CODES = new Set([
  "invalid-scope",
  "InvalidArg",
  "ObjectExpected",
  "StringExpected",
  "NumberExpected",
  "BooleanExpected",
]);
const DISPOSE = Symbol.dispose ?? Symbol.for("nodejs.dispose");

/** Opens a counter; throws `CounterOpenError` with the OS's reason if it can't. */
function openCounter(scope, options) {
  const allowMultiplexed = options?.allowMultiplexed === true;
  const binding = loadNativeBinding();
  let native;
  try {
    native = binding.openNativeCounter(scope ?? {});
  } catch (error) {
    if (INVALID_SCOPE_CODES.has(error?.code)) {
      throw new CounterUsageError("invalid-scope", error.message);
    }
    throw wrapNativeError(CounterOpenError, error);
  }
  return new InstructionCounter(native, allowMultiplexed);
}

class InstructionCounter {
  #native;
  #allowMultiplexed;

  constructor(native, allowMultiplexed) {
    this.#native = native;
    this.#allowMultiplexed = allowMultiplexed;
  }

  start() {
    try {
      this.#native.startCounting();
    } catch (error) {
      throw wrapNativeError(CounterUsageError, error);
    }
  }

  read() {
    let reading;
    try {
      reading = this.#native.readDelta();
    } catch (error) {
      throw wrapNativeError(CounterUsageError, error);
    }
    return this.#rejectMultiplexed(reading);
  }

  stop() {
    let reading;
    try {
      reading = this.#native.stopCounting();
    } catch (error) {
      throw wrapNativeError(CounterUsageError, error);
    }
    return this.#rejectMultiplexed(reading);
  }

  close() {
    this.#native.closeCounter();
  }

  [DISPOSE]() {
    this.close();
  }

  #rejectMultiplexed(reading) {
    if (reading.multiplexed && !this.#allowMultiplexed) {
      throw new MultiplexedReadError(reading);
    }
    return reading;
  }
}

/** Counting isn't possible here: `code` is the OS errno name (e.g. `EPERM`) or one of ours. */
class CounterOpenError extends Error {
  constructor(code, message) {
    super(message);
    this.name = "CounterOpenError";
    this.code = code;
  }
}

class MultiplexedReadError extends Error {
  constructor(reading) {
    super(
      `counter was multiplexed: ran ${reading.timeRunningNs} ns of ${reading.timeEnabledNs} ns enabled`,
    );
    this.name = "MultiplexedReadError";
    this.reading = reading;
  }
}

class CounterUsageError extends Error {
  constructor(code, message) {
    super(message);
    this.name = "CounterUsageError";
    this.code = code;
  }
}

/** The native error as one of our classes, keeping the `code` the addon set. */
function wrapNativeError(ErrorClass, error) {
  return typeof error?.code === "string" ? new ErrorClass(error.code, error.message) : error;
}

let loadedBinding;

function loadNativeBinding() {
  loadedBinding ??= resolveNativeBinding();
  return loadedBinding;
}

function resolveNativeBinding() {
  if (process.platform !== "linux") {
    throw new CounterOpenError("not-linux", `platform is ${process.platform}`);
  }
  const arch = SUPPORTED_ARCHES[process.arch];
  if (!arch) {
    throw new CounterOpenError("addon-missing", `no prebuilt binary for linux-${process.arch}`);
  }
  const failures = [];
  for (const candidate of listBindingCandidates(arch)) {
    try {
      return require(candidate);
    } catch (error) {
      failures.push(`${candidate}: ${error.message}`);
    }
  }
  throw new CounterOpenError("addon-missing", failures.join("; "));
}

function listBindingCandidates(arch) {
  const fileName = `instruction-counter.linux-${arch}-gnu.node`;
  return [
    process.env.IC_ADDON_PATH,
    join(__dirname, fileName),
    `instruction-counter-linux-${arch}-gnu`,
  ].filter(Boolean);
}

exports.openCounter = openCounter;
exports.InstructionCounter = InstructionCounter;
exports.CounterOpenError = CounterOpenError;
exports.MultiplexedReadError = MultiplexedReadError;
exports.CounterUsageError = CounterUsageError;
