const { join } = require("node:path");

const ERROR_PREFIX = "instruction-counter:";
const SUPPORTED_ARCHES = { x64: "x64", arm64: "arm64" };
const SCOPES = new Set(["thread", "process", "pid"]);
const DISPOSE = Symbol.dispose ?? Symbol.for("nodejs.dispose");

/** Opens a counter; throws `CounterOpenError` with the OS's reason if it can't. */
function openCounter(scope, options = {}) {
  validateScope(scope);
  const binding = loadNativeBinding();
  try {
    const native = binding.openNativeCounter({
      scope: scope.scope,
      pid: scope.pid,
      children: scope.children,
    });
    return new InstructionCounter(native, options.allowMultiplexed === true);
  } catch (error) {
    throw convertNativeError(error);
  }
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
      throw convertNativeError(error);
    }
  }

  read() {
    let reading;
    try {
      reading = this.#native.readDelta();
    } catch (error) {
      throw convertNativeError(error);
    }
    return this.#rejectMultiplexed(reading);
  }

  stop() {
    let reading;
    try {
      reading = this.#native.stopCounting();
    } catch (error) {
      throw convertNativeError(error);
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

/** Counting isn't possible: `code` says where it failed, the message says why. */
class CounterOpenError extends Error {
  constructor(code, errno, message) {
    super(message);
    this.name = "CounterOpenError";
    this.code = code;
    this.errno = errno;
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

function validateScope(scope) {
  if (!scope || typeof scope !== "object" || !SCOPES.has(scope.scope)) {
    throw new CounterUsageError(
      "invalid-scope",
      'scope must be { scope: "thread" | "process" | "pid" }',
    );
  }
  if (scope.scope === "pid" && !(Number.isInteger(scope.pid) && scope.pid > 0)) {
    throw new CounterUsageError("invalid-scope", "pid must be a positive integer");
  }
  if (scope.children !== undefined && typeof scope.children !== "boolean") {
    throw new CounterUsageError("invalid-scope", "children must be a boolean");
  }
}

function convertNativeError(error) {
  const message = typeof error?.message === "string" ? error.message : "";
  if (!message.startsWith(ERROR_PREFIX)) {
    return error;
  }
  const [code, errno, ...rest] = message.slice(ERROR_PREFIX.length).split(":");
  const detail = rest.join(":");
  if (code === "open-failed") {
    return new CounterOpenError(code, errno || undefined, detail);
  }
  return new CounterUsageError(code, detail);
}

let loadedBinding;

function loadNativeBinding() {
  loadedBinding ??= resolveNativeBinding();
  return loadedBinding;
}

function resolveNativeBinding() {
  if (process.platform !== "linux") {
    throw new CounterOpenError("not-linux", undefined, `platform is ${process.platform}`);
  }
  const arch = SUPPORTED_ARCHES[process.arch];
  if (!arch) {
    throw new CounterOpenError(
      "addon-missing",
      undefined,
      `no prebuilt binary for linux-${process.arch}`,
    );
  }
  const failures = [];
  for (const candidate of listBindingCandidates(arch)) {
    try {
      return require(candidate);
    } catch (error) {
      failures.push(`${candidate}: ${error.message}`);
    }
  }
  throw new CounterOpenError("addon-missing", undefined, failures.join("; "));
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
