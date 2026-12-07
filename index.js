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
  return new InstructionCounter(binding, native, allowMultiplexed);
}

class InstructionCounter {
  #binding;
  #nativeStart;
  #nativeRead;
  #nativeStop;
  #nativeClose;
  #allowMultiplexed;
  #measuring = false;

  constructor(binding, native, allowMultiplexed) {
    this.#binding = binding;
    this.#nativeStart = native.start;
    this.#nativeRead = native.read;
    this.#nativeStop = native.stop;
    this.#nativeClose = native.close;
    this.#allowMultiplexed = allowMultiplexed;
  }

  start() {
    this.#refuseWhileMeasuring();
    this.#start();
  }

  read() {
    try {
      this.#nativeRead();
    } catch (error) {
      throw wrapNativeError(CounterUsageError, error);
    }
    return this.#takeReading();
  }

  stop() {
    this.#refuseWhileMeasuring();
    return this.#stop();
  }

  measure(work) {
    this.#beginMeasuring();
    try {
      this.#start();
      const result = work();
      if (typeof result?.then === "function") {
        throw new CounterUsageError(
          "async-work",
          "measure() got a promise, so it would only count the synchronous part; use measureAsync()",
        );
      }
      return { result, reading: this.#stop() };
    } finally {
      this.#measuring = false;
    }
  }

  async measureAsync(work) {
    this.#beginMeasuring();
    try {
      this.#start();
      const result = await work();
      return { result, reading: this.#stop() };
    } finally {
      this.#measuring = false;
    }
  }

  close() {
    this.#nativeClose();
  }

  [DISPOSE]() {
    this.close();
  }

  #start() {
    try {
      this.#nativeStart();
    } catch (error) {
      throw wrapNativeError(CounterUsageError, error);
    }
  }

  #stop() {
    try {
      this.#nativeStop();
    } catch (error) {
      throw wrapNativeError(CounterUsageError, error);
    }
    return this.#takeReading();
  }

  #beginMeasuring() {
    this.#refuseWhileMeasuring();
    this.#measuring = true;
  }

  #refuseWhileMeasuring() {
    if (this.#measuring) {
      throw new CounterUsageError("busy", "a measurement is still running on this counter");
    }
  }

  // The native functions write each reading into one array per thread: instructions, enabled ns,
  // running ns, and 1 when multiplexed. It's read straight after the call that filled it.
  #takeReading() {
    const slots = this.#binding.reading;
    const reading = {
      instructions: slots[0],
      timeEnabledNs: slots[1],
      timeRunningNs: slots[2],
      multiplexed: slots[3] !== 0,
    };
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
  const fileName = `clockless.linux-${arch}-gnu.node`;
  return [
    process.env.CLOCKLESS_ADDON_PATH,
    join(__dirname, fileName),
    `clockless-linux-${arch}-gnu`,
  ].filter(Boolean);
}

exports.openCounter = openCounter;
exports.InstructionCounter = InstructionCounter;
exports.CounterOpenError = CounterOpenError;
exports.MultiplexedReadError = MultiplexedReadError;
exports.CounterUsageError = CounterUsageError;
