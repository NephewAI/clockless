const { join } = require("node:path");

const ERROR_PREFIX = "instruction-counter:";
const SUPPORTED_ARCHES = { x64: "x64", arm64: "arm64" };
const OPEN_REASONS = new Set([
  "not-linux",
  "addon-missing",
  "no-pmu",
  "paranoid",
  "seccomp",
  "multiplexed",
  "permission",
  "no-such-process",
  "resource-limit",
  "unknown",
]);
const SCOPES = new Set(["thread", "process", "pid"]);
const DISPOSE = Symbol.dispose ?? Symbol.for("nodejs.dispose");

class CounterOpenError extends Error {
  constructor(reason, errno, message) {
    super(message);
    this.name = "CounterOpenError";
    this.reason = reason;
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

class WrongThreadError extends Error {
  constructor(message) {
    super(message);
    this.name = "WrongThreadError";
  }
}

class CounterUsageError extends Error {
  constructor(code, message) {
    super(message);
    this.name = "CounterUsageError";
    this.code = code;
  }
}

let loadedBinding;

function loadNativeBinding() {
  loadedBinding ??= resolveNativeBinding();
  return loadedBinding;
}

function resolveNativeBinding() {
  if (process.platform !== "linux") {
    return { reason: "not-linux", detail: `platform is ${process.platform}` };
  }
  const arch = SUPPORTED_ARCHES[process.arch];
  if (!arch) {
    return { reason: "addon-missing", detail: `no prebuilt binary for linux-${process.arch}` };
  }
  const failures = [];
  for (const candidate of listBindingCandidates(arch)) {
    try {
      return { binding: require(candidate) };
    } catch (error) {
      failures.push(`${candidate}: ${error.message}`);
    }
  }
  return { reason: "addon-missing", detail: failures.join("; ") };
}

function listBindingCandidates(arch) {
  const fileName = `instruction-counter.linux-${arch}-gnu.node`;
  return [
    process.env.IC_ADDON_PATH,
    join(__dirname, fileName),
    `instruction-counter-linux-${arch}-gnu`,
  ].filter(Boolean);
}

function convertNativeError(error) {
  const message = typeof error?.message === "string" ? error.message : "";
  if (!message.startsWith(ERROR_PREFIX)) {
    return error;
  }
  const [code, errno, ...rest] = message.slice(ERROR_PREFIX.length).split(":");
  const detail = rest.join(":");
  const readable = [code, errno, detail].filter(Boolean).join(": ");
  if (OPEN_REASONS.has(code)) {
    return new CounterOpenError(code, errno || undefined, readable);
  }
  if (code === "wrong-thread") {
    return new WrongThreadError(readable);
  }
  return new CounterUsageError(code, readable);
}

function describeUnavailableReason(reason, report) {
  switch (reason) {
    case "paranoid":
      return `kernel.perf_event_paranoid is ${report.paranoid}; unprivileged counting needs 2 or lower`;
    case "seccomp":
      return "perf_event_open is blocked by a seccomp filter (for example Docker's default profile)";
    case "no-pmu":
      return "no usable hardware PMU (a VM or container without a virtual PMU)";
    case "permission":
      return "perf_event_open was denied (an LSM or missing capability)";
    case "multiplexed":
      return "the probe counter was multiplexed; another user holds the PMU counters";
    case "resource-limit":
      return "out of file descriptors or memory while opening the probe counter";
    default:
      return `perf_event_open failed${report.errno ? ` with ${report.errno}` : ""}`;
  }
}

let cachedCapability;

function checkCapability() {
  cachedCapability ??= probeCapability();
  return cachedCapability;
}

function probeCapability() {
  const loaded = loadNativeBinding();
  if (!loaded.binding) {
    return { available: false, reason: loaded.reason, detail: loaded.detail };
  }
  const native = loaded.binding.checkNativeCapability();
  if (native.available) {
    return { available: true, hybrid: native.hybrid, paranoid: native.paranoid ?? -1 };
  }
  const report = {
    available: false,
    reason: native.reason,
    detail: describeUnavailableReason(native.reason, native),
  };
  if (native.paranoid !== undefined && native.paranoid !== null) report.paranoid = native.paranoid;
  if (native.errno) report.errno = native.errno;
  return report;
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

function openCounter(scope, options = {}) {
  validateScope(scope);
  const loaded = loadNativeBinding();
  if (!loaded.binding) {
    throw new CounterOpenError(loaded.reason, undefined, loaded.detail);
  }
  try {
    const native = loaded.binding.openNativeCounter({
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

function runCalibrationSpin(iterations) {
  const loaded = loadNativeBinding();
  if (!loaded.binding) {
    throw new CounterOpenError(loaded.reason, undefined, loaded.detail);
  }
  return loaded.binding.runCalibrationSpin(iterations);
}

exports.checkCapability = checkCapability;
exports.openCounter = openCounter;
exports.runCalibrationSpin = runCalibrationSpin;
exports.InstructionCounter = InstructionCounter;
exports.CounterOpenError = CounterOpenError;
exports.MultiplexedReadError = MultiplexedReadError;
exports.WrongThreadError = WrongThreadError;
exports.CounterUsageError = CounterUsageError;
