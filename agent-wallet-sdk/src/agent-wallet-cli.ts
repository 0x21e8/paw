#!/usr/bin/env node

// @ts-nocheck
import * as util from "node:util";
import path from "node:path";
import { realpathSync } from "node:fs";
import { fileURLToPath, pathToFileURL } from "node:url";
import { randomUUID } from "node:crypto";
import { defaultBootstrapConfigPath, readBootstrapConfig } from "./bootstrap-config.js";

function parseArgs(input) {
  if (typeof util.parseArgs === "function") {
    return util.parseArgs(input);
  }

  const values = {};
  const positionals = [];
  const args = input.args ?? [];
  const options = input.options ?? {};

  for (let index = 0; index < args.length; index += 1) {
    const token = args[index];

    if (!token.startsWith("--")) {
      positionals.push(token);
      continue;
    }

    const optionToken = token.slice(2);
    const equalIndex = optionToken.indexOf("=");
    const optionName =
      equalIndex >= 0 ? optionToken.slice(0, equalIndex) : optionToken;
    const optionSpec = options[optionName];

    if (!optionSpec) {
      throw new Error(`Unknown option --${optionName}`);
    }

    const setValue = (rawValue) => {
      if (optionSpec.multiple) {
        values[optionName] = values[optionName] ?? [];
        values[optionName].push(rawValue);
        return;
      }

      values[optionName] = rawValue;
    };

    if (optionSpec.type === "boolean") {
      if (equalIndex >= 0) {
        const booleanText = optionToken.slice(equalIndex + 1).toLowerCase();
        if (booleanText === "true") {
          setValue(true);
        } else if (booleanText === "false") {
          setValue(false);
        } else {
          throw new Error(`Invalid boolean value for --${optionName}: ${booleanText}`);
        }
      } else {
        setValue(true);
      }
      continue;
    }

    let rawValue = equalIndex >= 0 ? optionToken.slice(equalIndex + 1) : undefined;
    if (rawValue === undefined) {
      if (index + 1 >= args.length) {
        throw new Error(`Option --${optionName} requires a value`);
      }
      rawValue = args[index + 1];
      index += 1;
    }

    setValue(rawValue);
  }

  return {
    values,
    positionals,
  };
}

async function loadSdk() {
  try {
    return await import("@agent-wallet/sdk");
  } catch {
    // Keep local repo workflows functional before package publication.
  }

  const candidates = [
    new URL("./index.js", import.meta.url),
  ];

  for (const candidate of candidates) {
    try {
      return await import(candidate.href);
    } catch {
      // continue
    }
  }

  throw new Error(
    "Unable to load @agent-wallet/sdk. Install the package or build local agent-wallet-sdk/dist.",
  );
}

const GLOBAL_FLAG_KEYS = Object.freeze({
  "timeout-ms": "timeoutMs",
  "poll-interval-ms": "pollIntervalMs",
  "dedup-key": "dedupKey",
  "trace-id": "traceId",
  profile: "profile",
  "canister-id": "canisterId",
  host: "host",
  "identity-path": "identityPath",
  "rpc-url": "rpcUrl",
});

const BUILTIN_PROFILES = Object.freeze({
  ic: Object.freeze({
    host: "https://icp-api.io",
  }),
  local: Object.freeze({
    host: "http://127.0.0.1:4943",
  }),
});

const GLOBAL_DEFAULTS = Object.freeze({
  profile: "ic",
  host: "https://icp-api.io",
  identityPath: "./agent-identity.json",
  timeoutMs: 300_000,
  pollIntervalMs: 2_000,
});
const REQUEST_RUN_JOURNAL_FILE_SUFFIX = ".agent-wallet-run-journal.json";
const REQUEST_RUN_JOURNAL_SCHEMA_VERSION = "aw-cli.run-journal.v1";

function coalesceLayerValue(...candidates) {
  for (const candidate of candidates) {
    if (candidate === undefined || candidate === null) {
      continue;
    }

    if (typeof candidate === "string") {
      const trimmed = candidate.trim();
      if (!trimmed) {
        continue;
      }
      return trimmed;
    }

    return candidate;
  }

  return undefined;
}

function parsePositiveInteger(value, flagName) {
  const parsed = typeof value === "number" ? value : Number.parseInt(String(value), 10);
  if (!Number.isInteger(parsed) || parsed <= 0) {
    throw new Error(`Invalid ${flagName}: expected a positive integer`);
  }

  return parsed;
}

function parseOptionalPositiveInteger(value, flagName) {
  if (value === undefined || value === null) {
    return undefined;
  }

  return parsePositiveInteger(value, flagName);
}

function parseCommaSeparatedList(value) {
  if (value === undefined || value === null) {
    return [];
  }

  if (Array.isArray(value)) {
    return value
      .flatMap((item) => String(item).split(","))
      .map((item) => String(item).trim())
      .filter(Boolean);
  }

  return String(value)
    .split(",")
    .map((item) => item.trim())
    .filter(Boolean);
}

function parsePolicyChangeDecision(value, flagName) {
  if (!value) {
    return undefined;
  }

  const normalized = String(value).toLowerCase();
  if (normalized === "approve") {
    return "Approve";
  }
  if (normalized === "reject") {
    return "Reject";
  }

  throw new Error(
    `Invalid ${flagName}: expected one of 'approve' or 'reject'`,
  );
}

const POLICY_GOVERNANCE_PROFILES = Object.freeze(["ic", "operator", "governance"]);

function assertPolicyMutationProfile(contextCommand, runtime) {
  const profile = String(runtime?.profile ?? GLOBAL_DEFAULTS.profile).toLowerCase();
  if (!POLICY_GOVERNANCE_PROFILES.includes(profile)) {
    throw new Error(
      `${contextCommand} requires an operator/governance profile.`,
    );
  }
}

function parseLongOptionToken(token) {
  const optionToken = token.slice(2);
  const equalIndex = optionToken.indexOf("=");
  if (equalIndex >= 0) {
    return {
      name: optionToken.slice(0, equalIndex),
      value: optionToken.slice(equalIndex + 1),
      consumedInline: true,
    };
  }

  return {
    name: optionToken,
    value: undefined,
    consumedInline: false,
  };
}

export function parseGlobalCliFlags(argv = []) {
  const globalFlags = {};
  let cursor = 0;

  while (cursor < argv.length) {
    const token = argv[cursor];
    if (!token.startsWith("-") || token === "--") {
      break;
    }
    if (!token.startsWith("--")) {
      break;
    }

    const parsedToken = parseLongOptionToken(token);
    const runtimeKey = GLOBAL_FLAG_KEYS[parsedToken.name];
    if (!runtimeKey) {
      throw new Error(`Unknown global option --${parsedToken.name}`);
    }

    let optionValue = parsedToken.value;
    if (!parsedToken.consumedInline) {
      if (cursor + 1 >= argv.length) {
        throw new Error(`Option --${parsedToken.name} requires a value`);
      }
      optionValue = argv[cursor + 1];
      cursor += 1;
    }

    globalFlags[runtimeKey] = optionValue;
    cursor += 1;
  }

  return {
    globalFlags,
    commandArgv: argv.slice(cursor),
  };
}

async function readProfileStore(profilePath) {
  try {
    const fs = await import("node:fs/promises");
    const raw = await fs.readFile(profilePath, "utf8");
    const decoded = JSON.parse(raw);
    if (!decoded || typeof decoded !== "object") {
      throw new Error("Profile file must be a JSON object");
    }

    const root = decoded.profiles && typeof decoded.profiles === "object"
      ? decoded.profiles
      : decoded;
    if (!root || typeof root !== "object") {
      throw new Error("Profile file must define profile objects");
    }

    return root;
  } catch (error) {
    if (error && typeof error === "object" && error.code === "ENOENT") {
      return {};
    }

    if (error instanceof Error) {
      throw new Error(`Invalid profile file: ${error.message}`);
    }

    throw new Error("Invalid profile file");
  }
}

function resolveProfileConfig(profileName, profileStore) {
  const builtInProfile = BUILTIN_PROFILES[profileName];
  const fileProfile = profileStore?.[profileName];
  if (fileProfile !== undefined && (typeof fileProfile !== "object" || fileProfile === null)) {
    throw new Error(`Invalid profile '${profileName}': expected an object`);
  }
  if (!builtInProfile && !fileProfile) {
    throw new Error(`Unknown profile '${profileName}'`);
  }

  return {
    ...(builtInProfile ?? {}),
    ...(fileProfile ?? {}),
  };
}

export function resolveGlobalRuntimeConfig(input = {}) {
  const globalFlags = input.globalFlags ?? {};
  const env = input.env ?? {};
  const profileConfig = input.profileConfig ?? {};
  const sidecarConfig = input.sidecarConfig ?? {};

  const profile = coalesceLayerValue(
    globalFlags.profile,
    env.AGENT_WALLET_PROFILE,
    profileConfig.profile,
    GLOBAL_DEFAULTS.profile,
  );
  const identityPath = coalesceLayerValue(
    globalFlags.identityPath,
    env.AGENT_WALLET_IDENTITY_PATH,
    profileConfig.identityPath,
    GLOBAL_DEFAULTS.identityPath,
  );
  const canisterId = coalesceLayerValue(
    globalFlags.canisterId,
    env.AGENT_WALLET_CANISTER_ID,
    profileConfig.canisterId,
    sidecarConfig?.canisterId,
  );
  const host = coalesceLayerValue(
    globalFlags.host,
    env.ICP_HOST,
    env.AGENT_WALLET_HOST,
    profileConfig.host,
    sidecarConfig?.host,
    GLOBAL_DEFAULTS.host,
  );
  const rpcUrl = coalesceLayerValue(
    globalFlags.rpcUrl,
    env.AGENT_WALLET_RPC_URL,
    env.EVM_RPC_URL,
    profileConfig.rpcUrl,
  );
  const dedupKey = coalesceLayerValue(
    globalFlags.dedupKey,
    env.AGENT_WALLET_DEDUP_KEY,
    profileConfig.dedupKey,
  );
  const traceId = coalesceLayerValue(
    globalFlags.traceId,
    env.AGENT_WALLET_TRACE_ID,
    profileConfig.traceId,
  );

  const timeoutRaw = coalesceLayerValue(
    globalFlags.timeoutMs,
    env.AGENT_WALLET_TIMEOUT_MS,
    profileConfig.timeoutMs,
    GLOBAL_DEFAULTS.timeoutMs,
  );
  const pollIntervalRaw = coalesceLayerValue(
    globalFlags.pollIntervalMs,
    env.AGENT_WALLET_POLL_INTERVAL_MS,
    profileConfig.pollIntervalMs,
    GLOBAL_DEFAULTS.pollIntervalMs,
  );
  const x402FacilitatorAllowlist = parseCommaSeparatedList(
    coalesceLayerValue(
      env.AGENT_WALLET_X402_FACILITATOR_ALLOWLIST,
      profileConfig.x402FacilitatorAllowlist,
    ),
  );

  return {
    profile,
    canisterId,
    host,
    identityPath,
    rpcUrl,
    dedupKey,
    traceId,
    timeoutMs: parsePositiveInteger(timeoutRaw, "--timeout-ms"),
    pollIntervalMs: parsePositiveInteger(pollIntervalRaw, "--poll-interval-ms"),
    x402FacilitatorAllowlist,
  };
}

export async function resolveCliRuntime(argv = process.argv.slice(2), options = {}) {
  const env = options.env ?? process.env;
  const parsed = options.parsedGlobalFlags ?? parseGlobalCliFlags(argv);

  const selectedProfile = coalesceLayerValue(
    parsed.globalFlags.profile,
    env.AGENT_WALLET_PROFILE,
    GLOBAL_DEFAULTS.profile,
  );
  const profileStore = options.profileStore ?? await readProfileStore(
    coalesceLayerValue(env.AGENT_WALLET_PROFILE_PATH, "./agent-wallet.profiles.json"),
  );
  const profileConfig = options.profileConfig ?? resolveProfileConfig(selectedProfile, profileStore);
  const preliminaryIdentityPath = coalesceLayerValue(
    parsed.globalFlags.identityPath,
    env.AGENT_WALLET_IDENTITY_PATH,
    profileConfig.identityPath,
    GLOBAL_DEFAULTS.identityPath,
  );
  const sidecarConfig = options.sidecarConfig !== undefined
    ? options.sidecarConfig
    : await readBootstrapConfig(defaultBootstrapConfigPath(preliminaryIdentityPath));

  return {
    commandArgv: parsed.commandArgv,
    runtime: resolveGlobalRuntimeConfig({
      globalFlags: parsed.globalFlags,
      env,
      profileConfig,
      sidecarConfig,
    }),
  };
}

function resolveRequestJournalPath(runtime) {
  return `${runtime.identityPath}${REQUEST_RUN_JOURNAL_FILE_SUFFIX}`;
}

async function readRequestJournal(runtime) {
  const path = resolveRequestJournalPath(runtime);
  try {
    // @ts-ignore - node built-in module types are not bundled in this repo root.
    const fs = await import("node:fs/promises");
    const raw = await fs.readFile(path, "utf8");
    const parsed = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object") {
      return undefined;
    }
    if (
      typeof parsed.traceId !== "string" ||
      typeof parsed.requestId !== "string" ||
      typeof parsed.dedupKey !== "string" ||
      typeof parsed.step !== "string"
    ) {
      return undefined;
    }

    return {
      traceId: parsed.traceId,
      requestId: parsed.requestId,
      dedupKey: parsed.dedupKey,
      step: parsed.step,
    };
  } catch (error) {
    if (error && error.code === "ENOENT") {
      return undefined;
    }
    throw error;
  }
}

async function writeRequestJournal(runtime, entry) {
  const path = resolveRequestJournalPath(runtime);
  // @ts-ignore - node built-in module types are not bundled in this repo root.
  const fs = await import("node:fs/promises");
  // @ts-ignore - node built-in module types are not not bundled in this repo root.
  const nodePath = await import("node:path");

  await fs.mkdir(nodePath.dirname(path), { recursive: true });
  await fs.writeFile(
    path,
    JSON.stringify({
      schemaVersion: REQUEST_RUN_JOURNAL_SCHEMA_VERSION,
      ...entry,
      updatedAtNs: `${Date.now()}000000`,
    }, null, 2),
    { mode: 0o600 },
  );
}

async function clearRequestJournal(runtime) {
  const path = resolveRequestJournalPath(runtime);
  try {
    // @ts-ignore - node built-in module types are not bundled in this repo root.
    const fs = await import("node:fs/promises");
    await fs.unlink(path);
  } catch (error) {
    if (error && error.code === "ENOENT") {
      return;
    }
    throw error;
  }
}

function buildRequestJournalStep(recovery) {
  if (recovery?.nextAction) {
    return recovery.nextAction;
  }

  return "request.complete";
}

async function persistRequestJournal(policyClient, runtime, requestId) {
  const requestState = await policyClient.getRequest(requestId);
  const recovery = buildRequestRecoveryResult(requestState);
  const step = buildRequestJournalStep(recovery);
  const entry = {
    traceId: runtime.traceId,
    requestId: recovery.request.id,
    dedupKey: recovery.request.dedupKey,
    step,
  };

  if (recovery.resumable) {
    await writeRequestJournal(runtime, entry);
    return recovery;
  }

  await clearRequestJournal(runtime);
  return recovery;
}

async function resolveRequestIdForResume(policyClient, wallet, input, runtime) {
  if (input.requestId || input.dedupKey) {
    return resolveRequestIdFromReference(policyClient, wallet, input);
  }

  const journal = await readRequestJournal(runtime);
  if (!journal) {
    return resolveRequestIdFromReference(policyClient, wallet, input);
  }

  if (runtime.traceId && journal.traceId && runtime.traceId !== journal.traceId) {
    throw new Error(
      "request resume requires --request-id or --dedup-key or active matching request journal entry",
    );
  }

  if (runtime.dedupKey && journal.dedupKey !== runtime.dedupKey) {
    throw new Error(
      "request resume requires --request-id or --dedup-key or matching dedup key in active request journal",
    );
  }

  return journal.requestId;
}

function buildWalletConfig(runtime, options = {}) {
  const includeInviteEnv = options.includeInviteEnv ?? true;

  return {
    canisterId: runtime.canisterId,
    host: runtime.host,
    identityPath: runtime.identityPath,
    inviteUrl:
      options.inviteUrl ??
      (includeInviteEnv ? process.env.AGENT_WALLET_INVITE_URL : undefined),
    inviteId:
      options.inviteId ??
      (includeInviteEnv ? process.env.AGENT_WALLET_INVITE_ID : undefined),
    inviteSecret:
      options.inviteSecret ??
      (includeInviteEnv ? process.env.AGENT_WALLET_INVITE_SECRET : undefined),
    defaultFacilitatorUrl: process.env.X402_FACILITATOR_URL,
    requireChallengeFacilitator: runtime.profile === "ic",
    allowedFacilitatorUrls: runtime.x402FacilitatorAllowlist,
    approvalPollIntervalMs: runtime.pollIntervalMs,
    defaultApprovalTimeoutMs: runtime.timeoutMs,
  };
}

function parseHeaders(input) {
  if (!input) {
    return undefined;
  }

  const values = Array.isArray(input) ? input : [input];
  const headers = {};

  for (const entry of values) {
    const idx = entry.indexOf(":");
    if (idx <= 0) {
      throw new Error(`Invalid --header value: ${entry}. Expected 'Key: Value'.`);
    }

    const key = entry.slice(0, idx).trim();
    const value = entry.slice(idx + 1).trim();
    headers[key] = value;
  }

  return headers;
}

async function loadCommandContext(command, runtime, options = {}) {
  const loadSdkFn = options.loadSdk ?? loadSdk;
  const sdk = await loadSdkFn();

  const wallet = await sdk.AgentWallet.create(buildWalletConfig(runtime));
  return {
    sdk,
    wallet,
    policyClient: wallet._debugCanisterClient(),
  };
}

function parsePolicyIdsInput(input, options = {}) {
  const { required = true } = options;

  if (input === undefined) {
    if (required) {
      throw new Error("Missing required --policy-ids");
    }

    return [];
  }

  const source = Array.isArray(input) ? input : [input];
  const raw = source
    .flatMap((item) => String(item).split(","))
    .map((item) => item.trim())
    .filter(Boolean);

  if (required && raw.length === 0) {
    throw new Error("Missing required --policy-ids");
  }

  return raw;
}

function parsePolicyDecisionInput(value) {
  if (!value) {
    throw new Error("change-decide requires --change-id and --decision");
  }

  const decision = parsePolicyChangeDecision(value, "--decision");
  if (!decision) {
    throw new Error("change-decide requires --decision");
  }

  return decision;
}

function parseJsonPayload(input, label) {
  if (!input) {
    throw new Error(`${label} is required`);
  }

  try {
    return JSON.parse(input);
  } catch (error) {
    throw new Error(`Invalid ${label} JSON: ${error.message}`);
  }
}

function createJsonRpcProvider(rpcUrl, headers = {}) {
  if (typeof fetch !== "function") {
    throw new Error("Global fetch is required for JSON-RPC broadcast (Node 18+)");
  }

  return {
    async request(input) {
      const response = await fetch(rpcUrl, {
        method: "POST",
        headers: {
          "content-type": "application/json",
          ...headers,
        },
        body: JSON.stringify({
          jsonrpc: "2.0",
          id: Date.now(),
          method: input.method,
          params: input.params,
        }),
      });
      if (!response.ok) {
        throw new Error(`RPC HTTP ${response.status}: ${await response.text()}`);
      }

      const payload = await response.json();
      if (payload?.error) {
        const message = payload.error.message ?? "unknown rpc error";
        throw new Error(`RPC error (${payload.error.code ?? "unknown"}): ${message}`);
      }

      return payload?.result;
    },
  };
}

function parseEnvelopeOptions(values) {
  if (
    !values.nonce ||
    !values["gas-limit"] ||
    !values["max-fee-per-gas"] ||
    !values["max-priority-fee-per-gas"]
  ) {
    throw new Error(
      "missing envelope values: require --nonce, --gas-limit, --max-fee-per-gas, --max-priority-fee-per-gas",
    );
  }

  return {
    nonce: values.nonce,
    gasLimit: values["gas-limit"],
    maxFeePerGas: values["max-fee-per-gas"],
    maxPriorityFeePerGas: values["max-priority-fee-per-gas"],
  };
}

const CLI_SCHEMA_VERSION = "aw-cli.v1";
export const CLI_EXIT_CODES = Object.freeze({
  success: 0,
  usageValidation: 2,
  configBootstrap: 3,
  authIdentityOnboarding: 4,
  policyDenied: 6,
  approvalTimeout: 7,
  executionInvalid: 8,
  replayConflict: 9,
  x402Failure: 10,
  callbackViolation: 11,
  deadlineExceeded: 12,
  upstreamTransport: 13,
  internalUnexpected: 14,
});

function stringifyJson(value) {
  return JSON.stringify(value, (_key, candidate) => {
    if (typeof candidate === "bigint") {
      return candidate.toString();
    }
    return candidate;
  });
}

function writeStdoutJson(value) {
  process.stdout.write(`${stringifyJson(value)}\n`);
}

function writeStderrJson(value) {
  process.stderr.write(`${stringifyJson(value)}\n`);
}

function resolveCommandId(rawCommand, rawSubcommand) {
  if (!rawCommand) {
    return "unknown";
  }

  if (rawCommand === "auth") {
    if (rawSubcommand === "claim") {
      return "auth.claim";
    }
    if (rawSubcommand === "status") {
      return "auth.status";
    }
    return "auth";
  }

  if (rawCommand === "wallet") {
    if (rawSubcommand === "show") {
      return "wallet.show";
    }
    if (rawSubcommand === "balance") {
      return "wallet.balance";
    }
    return "wallet";
  }

  if (rawCommand === "x402") {
    if (rawSubcommand === "pay") {
      return "x402.pay";
    }
    return "x402";
  }

  if (rawCommand === "request") {
    if (rawSubcommand === "list") {
      return "request.list";
    }
    if (rawSubcommand === "get") {
      return "request.get";
    }
    if (rawSubcommand === "wait") {
      return "request.wait";
    }
    if (rawSubcommand === "resume") {
      return "request.resume";
    }
    return "request";
  }

  if (rawCommand === "send") {
    return "send";
  }

  if (rawCommand === "tx") {
    if (rawSubcommand === "submit-network") {
      return "tx.submit-network";
    }
    if (rawSubcommand === "sign") {
      return "tx.sign";
    }
    if (rawSubcommand === "send-raw") {
      return "tx.send-raw";
    }
    if (rawSubcommand === "callback-hash") {
      return "tx.callback-hash";
    }
    if (rawSubcommand === "callback-finality") {
      return "tx.callback-finality";
    }
    return "tx";
  }

  if (rawCommand === "policy") {
    if (rawSubcommand === "create") {
      return "policy.create";
    }
    if (rawSubcommand === "simulate") {
      return "policy.simulate";
    }
    if (rawSubcommand === "change-submit") {
      return "policy.change-submit";
    }
    if (rawSubcommand === "change-decide") {
      return "policy.change-decide";
    }
    return "policy";
  }

  const commandMap = {
    transfer: "send.transfer",
    approve: "send.approve",
    call: "send.call",
    "sign-tx": "tx.sign",
    "send-raw": "tx.send-raw",
    info: "wallet.show",
  };

  return commandMap[rawCommand] ?? rawCommand;
}

function resolveCommandIdFromArgv(commandArgv = []) {
  return resolveCommandId(commandArgv[0], commandArgv[1]);
}

function valueFromShape(source, key) {
  if (!source || typeof source !== "object") {
    return undefined;
  }

  if (typeof source[key] === "string") {
    return source[key];
  }

  return undefined;
}

function extractReasonCode(source) {
  const direct = valueFromShape(source, "reasonCode");
  if (direct) {
    return direct;
  }

  if (source && typeof source === "object") {
    if (source.policyExplain && typeof source.policyExplain === "object") {
      const fromPolicyExplain = valueFromShape(source.policyExplain, "reasonCode");
      if (fromPolicyExplain) {
        return fromPolicyExplain;
      }
    }
    if (source.explain && typeof source.explain === "object") {
      const fromExplain = valueFromShape(source.explain, "reasonCode");
      if (fromExplain) {
        return fromExplain;
      }
    }
  }

  return undefined;
}

function extractPolicyDecision(source) {
  const direct = valueFromShape(source, "policyDecision");
  if (direct) {
    return direct;
  }

  return valueFromShape(source, "decision");
}

function extractEnvelopeMetadata(source) {
  return {
    requestId: valueFromShape(source, "requestId"),
    status: valueFromShape(source, "status"),
    reasonCode: extractReasonCode(source),
    policyDecision: extractPolicyDecision(source),
  };
}

function classifyErrorCategory(error, reasonCode) {
  if (reasonCode && reasonCode.toLowerCase().includes("policy")) {
    return "policy";
  }

  const message = error instanceof Error ? error.message : String(error);
  if (message.startsWith("Unknown command") || message.startsWith("Usage:")) {
    return "usage";
  }
  if (
    message.includes("Missing required") ||
    message.includes("requires --") ||
    message.includes("requires <") ||
    message.includes("requires subcommand") ||
    message.includes("Unknown option --") ||
    message.includes("Unknown global option --") ||
    message.includes("Invalid --")
  ) {
    return "validation";
  }
  if (message.includes("RPC") || message.includes("network")) {
    return "transport";
  }
  return "internal";
}

function inferRetryable(error) {
  const message = error instanceof Error ? error.message : String(error);
  return /timeout|temporar|transient|network|RPC HTTP 5/i.test(message);
}

function normalizeReasonCode(reasonCode) {
  if (typeof reasonCode !== "string") {
    return "";
  }

  return reasonCode.trim().toLowerCase();
}

function reasonCodeIs(reasonCode, value) {
  return reasonCode === value;
}

function reasonCodeHasPrefix(reasonCode, prefix) {
  return reasonCode.startsWith(`${prefix}_`) || reasonCode.startsWith(`${prefix}::`);
}

export function mapReasonCodeToExitCode(reasonCode) {
  const normalized = normalizeReasonCode(reasonCode);
  if (!normalized) {
    return undefined;
  }

  if (reasonCodeIs(normalized, "x402_timeout_exceeded")) {
    return CLI_EXIT_CODES.deadlineExceeded;
  }

  if (
    reasonCodeIs(normalized, "unauthorized_callback_caller") ||
    normalized.startsWith("invalid_transition::")
  ) {
    return CLI_EXIT_CODES.callbackViolation;
  }

  if (
    reasonCodeIs(normalized, "duplicate_dedup_key") ||
    reasonCodeIs(normalized, "replay_tx_hash") ||
    reasonCodeIs(normalized, "x402_nonce_replay") ||
    reasonCodeIs(normalized, "x402_result_replay") ||
    reasonCodeIs(normalized, "tx_hash_already_recorded")
  ) {
    return CLI_EXIT_CODES.replayConflict;
  }

  if (
    normalized.startsWith("preflight_") ||
    normalized.startsWith("execution_invalid_") ||
    reasonCodeIs(normalized, "execution_fee_cap_exceeded") ||
    reasonCodeIs(normalized, "token_balance_read_failed")
  ) {
    return CLI_EXIT_CODES.executionInvalid;
  }

  if (reasonCodeIs(normalized, "rpc_missing_for_chain")) {
    return CLI_EXIT_CODES.configBootstrap;
  }

  if (
    reasonCodeIs(normalized, "default_deny") ||
    normalized.startsWith("policy_") ||
    reasonCodeHasPrefix(normalized, "policy")
  ) {
    return CLI_EXIT_CODES.policyDenied;
  }

  if (
    normalized.startsWith("invite_") ||
    normalized.startsWith("signup_invite_") ||
    normalized.startsWith("agent_") ||
    normalized.startsWith("user_") ||
    reasonCodeIs(normalized, "anonymous_principal_not_allowed") ||
    reasonCodeIs(normalized, "unauthorized_signer")
  ) {
    return CLI_EXIT_CODES.authIdentityOnboarding;
  }

  if (reasonCodeIs(normalized, "state_ambiguous_retry_blocked")) {
    return CLI_EXIT_CODES.callbackViolation;
  }

  if (normalized.startsWith("x402_")) {
    return CLI_EXIT_CODES.x402Failure;
  }

  if (normalized.startsWith("config_") || normalized.startsWith("bootstrap_")) {
    return CLI_EXIT_CODES.configBootstrap;
  }

  return undefined;
}

function normalizeErrorMessage(error) {
  if (error instanceof Error) {
    return error.message;
  }

  return String(error);
}

function isConfigBootstrapMessage(message) {
  return (
    message.includes("Missing canister id") ||
    message.includes("Bootstrap ") ||
    message.includes("profile") ||
    message.includes("Invalid invite credentials") ||
    message.includes("Unsupported bootstrap config version") ||
    message.includes("Invalid bootstrap config file")
  );
}

function isApprovalTimeout(message, status) {
  if (status === "PendingApproval") {
    return true;
  }

  return /timed out waiting for request approval/i.test(message);
}

function isDeadlineExceeded(message) {
  return /\bdeadline\b|\btimeout\b|\btimed out\b/i.test(message);
}

function isTransportMessage(message) {
  return (
    message.includes("RPC HTTP") ||
    message.includes("RPC error") ||
    message.includes("fetch failed") ||
    /\bECONNREFUSED\b|\bECONNRESET\b|\bENOTFOUND\b|\bEAI_AGAIN\b|\bETIMEDOUT\b/i.test(message)
  );
}

export function resolveFailureExitCode(error, errorEnvelope = {}) {
  const reasonCode = errorEnvelope.reasonCode;
  const mappedByReason = mapReasonCodeToExitCode(reasonCode);
  if (mappedByReason !== undefined) {
    return mappedByReason;
  }

  const category = errorEnvelope?.error?.category;
  const status = errorEnvelope?.status;
  const message = normalizeErrorMessage(error);

  if (isApprovalTimeout(message, status)) {
    return CLI_EXIT_CODES.approvalTimeout;
  }

  if (category === "usage" || category === "validation") {
    return CLI_EXIT_CODES.usageValidation;
  }

  if (isConfigBootstrapMessage(message)) {
    return CLI_EXIT_CODES.configBootstrap;
  }

  if (
    /\binvite_|agent_not_active|agent_not_found|anonymous_principal_not_allowed\b/i.test(message)
  ) {
    return CLI_EXIT_CODES.authIdentityOnboarding;
  }

  if (category === "policy") {
    return CLI_EXIT_CODES.policyDenied;
  }

  if (
    /\bpreflight_|execution_invalid_|execution_fee_cap_exceeded|token_balance_read_failed\b/i.test(
      message,
    )
  ) {
    return CLI_EXIT_CODES.executionInvalid;
  }

  if (/\bduplicate_dedup_key|replay_tx_hash|x402_nonce_replay|x402_result_replay\b/i.test(message)) {
    return CLI_EXIT_CODES.replayConflict;
  }

  if (
    /\bunauthorized_callback_caller|invalid_transition::/i.test(message)
  ) {
    return CLI_EXIT_CODES.callbackViolation;
  }

  if (isDeadlineExceeded(message)) {
    return CLI_EXIT_CODES.deadlineExceeded;
  }

  if (category === "transport" || isTransportMessage(message)) {
    return CLI_EXIT_CODES.upstreamTransport;
  }

  if (/\bx402_/i.test(message) || /\bx402\b/i.test(message)) {
    return CLI_EXIT_CODES.x402Failure;
  }

  return CLI_EXIT_CODES.internalUnexpected;
}

function buildSuccessEnvelope(command, traceId, result) {
  const metadata = extractEnvelopeMetadata(result);
  return {
    schemaVersion: CLI_SCHEMA_VERSION,
    ok: true,
    command,
    traceId,
    timestamp: new Date().toISOString(),
    ...(metadata.requestId ? { requestId: metadata.requestId } : {}),
    ...(metadata.status ? { status: metadata.status } : {}),
    ...(metadata.reasonCode ? { reasonCode: metadata.reasonCode } : {}),
    ...(metadata.policyDecision ? { policyDecision: metadata.policyDecision } : {}),
    result: result ?? {},
  };
}

function buildErrorEnvelope(command, traceId, error) {
  const metadata = extractEnvelopeMetadata(error);
  const reasonCode = metadata.reasonCode;

  return {
    schemaVersion: CLI_SCHEMA_VERSION,
    ok: false,
    command,
    traceId,
    timestamp: new Date().toISOString(),
    ...(metadata.requestId ? { requestId: metadata.requestId } : {}),
    ...(metadata.status ? { status: metadata.status } : {}),
    ...(reasonCode ? { reasonCode } : {}),
    ...(metadata.policyDecision ? { policyDecision: metadata.policyDecision } : {}),
    error: {
      category: classifyErrorCategory(error, reasonCode),
      message: error instanceof Error ? error.message : String(error),
      retryable: inferRetryable(error),
    },
  };
}

const X402_SHORT_OPTION_ALIASES = Object.freeze({
  "-X": "--method",
  "-d": "--data",
  "-q": "--query",
  "-h": "--headers-json",
});

function expandX402PayArgv(argv) {
  const expanded = [];

  for (const token of argv) {
    if (token === "--") {
      expanded.push(token);
      continue;
    }

    if (X402_SHORT_OPTION_ALIASES[token]) {
      expanded.push(X402_SHORT_OPTION_ALIASES[token]);
      continue;
    }

    let consumed = false;
    for (const [shortFlag, longFlag] of Object.entries(X402_SHORT_OPTION_ALIASES)) {
      if (token.startsWith(shortFlag) && token.length > shortFlag.length) {
        expanded.push(longFlag, token.slice(shortFlag.length));
        consumed = true;
        break;
      }
    }

    if (!consumed) {
      expanded.push(token);
    }
  }

  return expanded;
}

function parseHeaderJson(value) {
  if (!value) {
    return undefined;
  }

  let decoded;
  try {
    decoded = JSON.parse(value);
  } catch (error) {
    throw new Error(`Invalid --headers JSON: ${error.message}`);
  }

  if (!decoded || typeof decoded !== "object" || Array.isArray(decoded)) {
    throw new Error("Invalid --headers JSON: expected an object");
  }

  const headers = {};
  for (const [key, headerValue] of Object.entries(decoded)) {
    if (headerValue === undefined || headerValue === null) {
      continue;
    }
    headers[String(key)] = String(headerValue);
  }

  return headers;
}

function applyQueryParams(baseUrl, queryInput) {
  if (!queryInput) {
    return baseUrl;
  }

  const url = new URL(baseUrl);
  const trimmed = String(queryInput).trim();
  if (!trimmed) {
    return url.toString();
  }

  if (trimmed.startsWith("{")) {
    let decoded;
    try {
      decoded = JSON.parse(trimmed);
    } catch (error) {
      throw new Error(`Invalid --query JSON: ${error.message}`);
    }

    if (!decoded || typeof decoded !== "object" || Array.isArray(decoded)) {
      throw new Error("Invalid --query JSON: expected an object");
    }

    for (const [key, value] of Object.entries(decoded)) {
      if (Array.isArray(value)) {
        for (const item of value) {
          url.searchParams.append(String(key), String(item));
        }
      } else if (value !== undefined && value !== null) {
        url.searchParams.set(String(key), String(value));
      }
    }

    return url.toString();
  }

  const queryString = trimmed.startsWith("?") ? trimmed.slice(1) : trimmed;
  const params = new URLSearchParams(queryString);
  for (const [key, value] of params.entries()) {
    url.searchParams.append(key, value);
  }

  return url.toString();
}

function parseX402PayInput(argv, runtime) {
  const expandedArgv = expandX402PayArgv(argv);
  const { values, positionals } = parseArgs({
    args: expandedArgv,
    allowPositionals: true,
    options: {
      method: { type: "string" },
      data: { type: "string" },
      query: { type: "string" },
      "headers-json": { type: "string" },
      header: { type: "string", multiple: true },
      explanation: { type: "string" },
      "dedup-key": { type: "string" },
      "max-amount": { type: "string" },
      "wait-for-approval": { type: "boolean" },
      "approval-timeout-ms": { type: "string" },
    },
  });
  const url = positionals[0];

  if (!url) {
    throw new Error("x402 pay requires <url>");
  }

  const dedupKey = values["dedup-key"] ?? runtime.dedupKey;
  if (!dedupKey) {
    throw new Error("x402 pay requires --dedup-key");
  }

  const headers = {
    ...(parseHeaderJson(values["headers-json"]) ?? {}),
    ...(parseHeaders(values.header) ?? {}),
  };
  return {
    url: applyQueryParams(url, values.query),
    init: {
      method: values.method,
      body: values.data,
      headers: Object.keys(headers).length > 0 ? headers : undefined,
    },
    paymentOptions: {
      explanation: values.explanation,
      dedupKey,
      ...(values["max-amount"] !== undefined ? { maxAmount: values["max-amount"] } : {}),
      ...(values["wait-for-approval"] ? { waitForApproval: true } : {}),
      approvalTimeoutMs: parseOptionalPositiveInteger(
        values["approval-timeout-ms"],
        "--approval-timeout-ms",
      ) ?? runtime.timeoutMs,
    },
  };
}

async function runX402Pay(wallet, input) {
  const response = await wallet.fetchWithPayment(
    input.url,
    input.init,
    input.paymentOptions,
  );

  return {
    status: response.status,
    headers: Object.fromEntries(response.headers.entries()),
    body: await response.text(),
  };
}

async function runTransfer(wallet, argv, runtime) {
  const { values } = parseArgs({
    args: argv,
    options: {
      "chain-id": { type: "string" },
      token: { type: "string" },
      to: { type: "string" },
      amount: { type: "string" },
      explanation: { type: "string" },
      "dedup-key": { type: "string" },
      "wallet-id": { type: "string" },
    },
  });

  if (!values["chain-id"] || !values.to || !values.amount || !values.explanation) {
    throw new Error("transfer requires --chain-id, --to, --amount, and --explanation");
  }

  const result = await wallet.transfer({
    chainId: Number(values["chain-id"]),
    token: values.token,
    to: values.to,
    amount: values.amount,
    explanation: values.explanation,
    dedupKey: values["dedup-key"] ?? runtime.dedupKey,
    walletId: values["wallet-id"],
  });

  return result;
}

async function runApprove(wallet, argv, runtime) {
  const { values } = parseArgs({
    args: argv,
    options: {
      "chain-id": { type: "string" },
      token: { type: "string" },
      spender: { type: "string" },
      amount: { type: "string" },
      explanation: { type: "string" },
      "dedup-key": { type: "string" },
      "wallet-id": { type: "string" },
    },
  });

  if (!values["chain-id"] || !values.token || !values.spender || !values.amount || !values.explanation) {
    throw new Error(
      "approve requires --chain-id, --token, --spender, --amount, and --explanation",
    );
  }

  const result = await wallet.approve({
    chainId: Number(values["chain-id"]),
    token: values.token,
    spender: values.spender,
    amount: values.amount,
    explanation: values.explanation,
    dedupKey: values["dedup-key"] ?? runtime.dedupKey,
    walletId: values["wallet-id"],
  });

  return result;
}

async function runContractCall(wallet, argv, runtime) {
  const { values } = parseArgs({
    args: argv,
    options: {
      "chain-id": { type: "string" },
      to: { type: "string" },
      calldata: { type: "string" },
      value: { type: "string" },
      explanation: { type: "string" },
      "dedup-key": { type: "string" },
      "wallet-id": { type: "string" },
    },
  });

  if (!values["chain-id"] || !values.to || !values.calldata || !values.explanation) {
    throw new Error("call requires --chain-id, --to, --calldata, and --explanation");
  }

  const result = await wallet.contractCall({
    chainId: Number(values["chain-id"]),
    to: values.to,
    calldata: values.calldata,
    value: values.value,
    explanation: values.explanation,
    dedupKey: values["dedup-key"] ?? runtime.dedupKey,
    walletId: values["wallet-id"],
  });

  return result;
}

async function runSignTx(wallet, argv) {
  const { values } = parseArgs({
    args: argv,
    options: {
      "request-id": { type: "string" },
      nonce: { type: "string" },
      "gas-limit": { type: "string" },
      "max-fee-per-gas": { type: "string" },
      "max-priority-fee-per-gas": { type: "string" },
    },
  });

  if (!values["request-id"]) {
    throw new Error("sign-tx requires --request-id");
  }

  const envelopeOptions = parseEnvelopeOptions(values);
  const result = await wallet.buildSignedEvmTransaction({
    requestId: values["request-id"],
    ...envelopeOptions,
  });
  return result;
}

async function runSendRaw(_wallet, argv, runtime) {
  const { values } = parseArgs({
    args: argv,
    options: {
      "rpc-url": { type: "string" },
      "raw-tx-hex": { type: "string" },
      header: { type: "string", multiple: true },
    },
  });

  const rpcUrl = values["rpc-url"] ?? runtime.rpcUrl;
  if (!rpcUrl || !values["raw-tx-hex"]) {
    throw new Error("send-raw requires --rpc-url and --raw-tx-hex");
  }

  const provider = createJsonRpcProvider(rpcUrl, parseHeaders(values.header));
  const txHash = await provider.request({
    method: "eth_sendRawTransaction",
    params: [values["raw-tx-hex"]],
  });
  if (typeof txHash !== "string") {
    throw new Error(`RPC returned non-string tx hash: ${typeof txHash}`);
  }

  return {
    txHash,
  };
}

async function runExecute(wallet, argv, runtime) {
  const { values } = parseArgs({
    args: argv,
    options: {
      "request-id": { type: "string" },
      "rpc-url": { type: "string" },
      nonce: { type: "string" },
      "gas-limit": { type: "string" },
      "max-fee-per-gas": { type: "string" },
      "max-priority-fee-per-gas": { type: "string" },
      "wait-for-approval": { type: "boolean" },
      "approval-timeout-ms": { type: "string" },
      "approval-interval-ms": { type: "string" },
      header: { type: "string", multiple: true },
    },
  });

  const rpcUrl = values["rpc-url"] ?? runtime.rpcUrl;
  if (!values["request-id"] || !rpcUrl) {
    throw new Error("execute requires --request-id and --rpc-url");
  }

  const envelopeOptions = parseEnvelopeOptions(values);
  const waitForApproval = values["wait-for-approval"]
    ? {
        timeoutMs: parseOptionalPositiveInteger(
          values["approval-timeout-ms"],
          "--approval-timeout-ms",
        ) ?? runtime.timeoutMs,
        intervalMs: parseOptionalPositiveInteger(
          values["approval-interval-ms"],
          "--approval-interval-ms",
        ) ?? runtime.pollIntervalMs,
      }
    : undefined;
  const provider = createJsonRpcProvider(rpcUrl, parseHeaders(values.header));
  const result = await wallet.executeRequest(
    values["request-id"],
    provider,
    envelopeOptions,
    values["wait-for-approval"]
      ? {
          waitForApproval,
        }
      : {},
  );

  return {
    ...result,
    status: result.status ?? result.callbackStatus,
  };
}

async function runInfo(wallet) {
  const info = await wallet.getWalletInfo();
  return info;
}

function isHexAddress(value) {
  return /^0x[a-fA-F0-9]{40}$/.test(value);
}

function normalizeHexAddress(value, label) {
  if (typeof value !== "string" || !isHexAddress(value)) {
    throw new Error(`Invalid ${label}: expected 0x-prefixed 20-byte hex address`);
  }

  return value.toLowerCase();
}

function normalizeBlockTag(value) {
  if (value === undefined) {
    return "latest";
  }

  const normalized = String(value).trim().toLowerCase();
  if (!normalized) {
    return "latest";
  }

  if (
    normalized === "latest" ||
    normalized === "safe" ||
    normalized === "finalized" ||
    /^0x[0-9a-f]+$/.test(normalized)
  ) {
    return normalized;
  }

  throw new Error("Invalid --block: expected latest|safe|finalized|<hex>");
}

function encodeErc20BalanceOfCall(address) {
  const normalizedAddress = normalizeHexAddress(address, "wallet address");
  const selector = "70a08231";
  const paddedAddress = normalizedAddress.slice(2).padStart(64, "0");
  return `0x${selector}${paddedAddress}`;
}

function parseWalletShowInput(argv) {
  const { values } = parseArgs({
    args: argv,
    options: {
      "chain-id": { type: "string" },
      "wallet-id": { type: "string" },
    },
  });

  if (!values["chain-id"]) {
    throw new Error("wallet show requires --chain-id");
  }

  return {
    chainId: parsePositiveInteger(values["chain-id"], "--chain-id"),
    walletId: values["wallet-id"],
  };
}

async function runWalletShow(wallet, input) {
  const info = await wallet.getWalletInfo();
  if (input.walletId && input.walletId !== info.walletId) {
    throw new Error("wallet show resolved wallet id does not match --wallet-id");
  }

  return {
    walletId: info.walletId,
    evmAddress: info.evmAddress,
    chainId: input.chainId,
  };
}

function parseWalletBalanceInput(argv, runtime) {
  const { values } = parseArgs({
    args: argv,
    options: {
      "chain-id": { type: "string" },
      "wallet-id": { type: "string" },
      token: { type: "string", multiple: true },
      block: { type: "string" },
      strict: { type: "boolean" },
      "rpc-url": { type: "string" },
      header: { type: "string", multiple: true },
    },
  });

  if (!values["chain-id"]) {
    throw new Error("wallet balance requires --chain-id");
  }

  const chainId = parsePositiveInteger(values["chain-id"], "--chain-id");
  const rpcUrl = values["rpc-url"] ?? runtime.rpcUrl;
  if (!rpcUrl) {
    const error = new Error(`Missing RPC URL for chain ${chainId}`);
    error.reasonCode = "rpc_missing_for_chain";
    throw error;
  }

  const tokenInputs = Array.isArray(values.token)
    ? values.token
    : values.token
      ? [values.token]
      : [];
  const tokens = tokenInputs.map((token) => normalizeHexAddress(token, "--token"));

  return {
    chainId,
    walletId: values["wallet-id"],
    blockTag: normalizeBlockTag(values.block),
    strict: values.strict === true,
    rpcUrl,
    rpcHeaders: parseHeaders(values.header),
    tokens,
  };
}

function parseRequestReferenceInput(argv, runtime, options = {}) {
  const { required = true, commandLabel = "request" } = options;
  const { values } = parseArgs({
    args: argv,
    options: {
      "request-id": { type: "string" },
      "wallet-id": { type: "string" },
      "dedup-key": { type: "string" },
    },
  });

  const dedupKey = values["dedup-key"] ?? runtime.dedupKey;
  const requestId = values["request-id"];

  if (!requestId && required && !dedupKey) {
    throw new Error(`${commandLabel} requires --request-id or --dedup-key`);
  }

  return {
    requestId,
    walletId: values["wallet-id"],
    dedupKey,
  };
}

function parseRequestListInput(argv, runtime) {
  const { values } = parseArgs({
    args: argv,
    options: {
      "wallet-id": { type: "string" },
      "dedup-key": { type: "string" },
    },
  });

  return {
    walletId: values["wallet-id"],
    dedupKey: values["dedup-key"] ?? runtime.dedupKey,
  };
}

function resolveRequestIdFromReference(policyClient, wallet, input) {
  return (async () => {
    if (input.requestId) {
      return input.requestId;
    }

    const walletInfo = await wallet.getWalletInfo();
    const walletId = input.walletId ?? walletInfo.walletId;
    if (input.walletId && input.walletId !== walletInfo.walletId) {
      throw new Error("request resolved wallet id does not match --wallet-id");
    }

    const requestList = await policyClient.listWalletRequests(walletId);
    const candidates = requestList.items.filter((request) => request.dedupKey === input.dedupKey);
    if (candidates.length === 0) {
      throw new Error("request not found for supplied --dedup-key");
    }
    if (candidates.length > 1) {
      throw new Error("request lookup by dedup key is ambiguous");
    }

    return candidates[0].id;
  })();
}

function buildRequestRecoveryResult(requestState) {
  const status = requestState.request.status;
  const nextAction = requestNextAction(status);

  return {
    request: requestState.request,
    auditEvents: requestState.auditEvents,
    nextAction,
    resumable: requestStateIsResumable(status),
  };
}

function requestStateIsResumable(status) {
  return !(
    status === "Confirmed" ||
    status === "Failed" ||
    status === "Cancelled" ||
    status === "PaymentFailed" ||
    status === "PaidAndDelivered" ||
    status === "Rejected"
  );
}

function requestNextAction(status) {
  if (status === "Created" || status === "PendingApproval") {
    return "request wait";
  }

  if (status === "Approved") {
    return "tx submit-network";
  }

  if (status === "Processing") {
    return "tx callback-finality";
  }

  return undefined;
}

function normalizeUnsignedBigInt(value, label) {
  const parsed = typeof value === "bigint" ? value : BigInt(String(value));
  if (parsed < 0n) {
    throw new Error(`Invalid ${label}: expected a non-negative integer`);
  }

  return parsed;
}

function parseRequestResumeInput(argv, runtime, options = {}) {
  const { required = true } = options;
  const { values } = parseArgs({
    args: argv,
    options: {
      "request-id": { type: "string" },
      "wallet-id": { type: "string" },
      "dedup-key": { type: "string" },
      "rpc-url": { type: "string" },
      "wait-for-approval": { type: "boolean" },
      "approval-timeout-ms": { type: "string" },
      "approval-interval-ms": { type: "string" },
      nonce: { type: "string" },
      "gas-limit": { type: "string" },
      "max-fee-per-gas": { type: "string" },
      "max-priority-fee-per-gas": { type: "string" },
      header: { type: "string", multiple: true },
      "tx-hash": { type: "string" },
      status: { type: "string" },
      "block-number": { type: "string" },
      reason: { type: "string" },
    },
  });

  const dedupKey = values["dedup-key"] ?? runtime.dedupKey;
  if (!values["request-id"] && !dedupKey && required) {
    throw new Error("request resume requires --request-id or --dedup-key");
  }

  const hasExecution = Boolean(
    values.nonce ||
      values["gas-limit"] ||
      values["max-fee-per-gas"] ||
      values["max-priority-fee-per-gas"] ||
      values["rpc-url"] ||
      values.header !== undefined ||
      values["wait-for-approval"],
  );
  const hasExecutionEnvelope = Boolean(
    values.nonce ||
      values["gas-limit"] ||
      values["max-fee-per-gas"] ||
      values["max-priority-fee-per-gas"],
  );
  const hasFinality = Boolean(
    values.status ||
      values["block-number"] ||
      values.reason,
  );

  if (hasFinality && (!values.status || values["block-number"] === undefined)) {
    throw new Error("request resume finality callback requires --status --block-number");
  }

  const envelopeOptions = hasExecutionEnvelope ? parseEnvelopeOptions(values) : {};
  const rpcUrl = values["rpc-url"] ?? runtime.rpcUrl;
  const headers = parseHeaders(values.header);
  const waitForApproval = values["wait-for-approval"]
    ? {
        timeoutMs: parseOptionalPositiveInteger(
          values["approval-timeout-ms"],
          "--approval-timeout-ms",
        ) ?? runtime.timeoutMs,
        intervalMs: parseOptionalPositiveInteger(
          values["approval-interval-ms"],
          "--approval-interval-ms",
        ) ?? runtime.pollIntervalMs,
      }
    : undefined;

  const finality = hasFinality
    ? {
        status: values.status,
        blockNumber: normalizeUnsignedBigInt(values["block-number"], "--block-number"),
        reason: values.reason,
      }
    : undefined;

  return {
    requestId: values["request-id"],
    dedupKey,
    walletId: values["wallet-id"],
    hasExecution,
    hasExecutionEnvelope,
    requestStatusHash: values["tx-hash"],
    rpcUrl,
    envelopeOptions,
    headers,
    waitForApproval,
    finality,
    finalityStatus: values.status,
    hasFinality,
  };
}

async function waitForRequestState(policyClient, requestId, runtime) {
  const isSettled = (status) =>
    status !== "PendingApproval" && status !== "Created";
  const startedAtMs = Date.now();
  let requestState = await policyClient.getRequest(requestId);

  while (!isSettled(requestState.request.status)) {
    if (Date.now() - startedAtMs >= runtime.timeoutMs) {
      const error = new Error(`request wait timed out for ${requestId}`);
      throw error;
    }

    await new Promise((resolve) => setTimeout(resolve, runtime.pollIntervalMs));
    requestState = await policyClient.getRequest(requestId);
  }

  return requestState;
}

async function runWalletBalance(wallet, input) {
  const info = await wallet.getWalletInfo();
  if (input.walletId && input.walletId !== info.walletId) {
    throw new Error("wallet balance resolved wallet id does not match --wallet-id");
  }

  const provider = createJsonRpcProvider(input.rpcUrl, input.rpcHeaders);
  const nativeBalance = await provider.request({
    method: "eth_getBalance",
    params: [info.evmAddress, input.blockTag],
  });
  if (typeof nativeBalance !== "string") {
    throw new Error(`RPC returned non-string native balance: ${typeof nativeBalance}`);
  }

  const tokenBalances = [];
  for (const token of input.tokens) {
    try {
      const tokenBalance = await provider.request({
        method: "eth_call",
        params: [
          {
            to: token,
            data: encodeErc20BalanceOfCall(info.evmAddress),
          },
          input.blockTag,
        ],
      });

      if (typeof tokenBalance !== "string") {
        throw new Error(`RPC returned non-string token balance: ${typeof tokenBalance}`);
      }

      tokenBalances.push({
        token,
        ok: true,
        balance: tokenBalance,
      });
    } catch (error) {
      tokenBalances.push({
        token,
        ok: false,
        reasonCode: "token_balance_read_failed",
        message: normalizeErrorMessage(error),
      });
    }
  }

  const tokenFailures = tokenBalances.filter((entry) => entry.ok === false);
  if (input.strict && tokenFailures.length > 0) {
    const error = new Error(`Token balance read failed for ${tokenFailures.length} token(s)`);
    error.reasonCode = "token_balance_read_failed";
    error.tokenFailures = tokenFailures;
    throw error;
  }

  return {
    walletId: info.walletId,
    evmAddress: info.evmAddress,
    chainId: input.chainId,
    blockTag: input.blockTag,
    nativeBalance,
    tokenBalances,
  };
}

async function runRequestGet(policyClient, wallet, runtime, input) {
  const requestId = await resolveRequestIdFromReference(policyClient, wallet, input);
  const requestState = await policyClient.getRequest(requestId);
  const result = buildRequestRecoveryResult(requestState);
  await persistRequestJournal(policyClient, runtime, requestId);
  return result;
}

async function runRequestWait(policyClient, wallet, runtime, input) {
  const requestId = await resolveRequestIdFromReference(policyClient, wallet, input);
  const requestState = await waitForRequestState(policyClient, requestId, runtime);
  const result = {
    ...buildRequestRecoveryResult(requestState),
  };
  await persistRequestJournal(policyClient, runtime, requestId);
  return result;
}

async function runRequestResume(context, input, runtime) {
  const { policyClient, wallet } = context;
  const requestId = await resolveRequestIdForResume(policyClient, wallet, input, runtime);
  const requestState = await policyClient.getRequest(requestId);
  let requestStateSnapshot = requestState;
  const recovery = buildRequestRecoveryResult(requestStateSnapshot);

  if (!recovery.resumable) {
    await persistRequestJournal(policyClient, runtime, requestId);
    return recovery;
  }

  if (recovery.nextAction === "request wait") {
    if (!input.hasExecution && !input.hasFinality && !input.requestStatusHash) {
      await persistRequestJournal(policyClient, runtime, requestId);
      return recovery;
    }

    if (input.hasExecution && input.hasExecutionEnvelope && input.rpcUrl) {
      const provider = createJsonRpcProvider(input.rpcUrl, input.headers);
      const executeResult = await wallet.executeRequest(
        requestId,
        provider,
        input.envelopeOptions,
        input.waitForApproval ? { waitForApproval: input.waitForApproval } : {},
      );
      requestStateSnapshot = await policyClient.getRequest(requestId);
      await persistRequestJournal(policyClient, runtime, requestId);
      return {
        requestId,
        ...buildRequestRecoveryResult(requestStateSnapshot),
        ...executeResult,
        status: executeResult.status ?? executeResult.callbackStatus,
      };
    }

    const resumed = await runRequestWait(policyClient, wallet, runtime, { requestId });
    return resumed;
  }

  if (recovery.nextAction === "tx submit-network") {
    if (!input.hasExecution) {
      await persistRequestJournal(policyClient, runtime, requestId);
      return recovery;
    }

    if (!input.hasExecutionEnvelope) {
      throw new Error("request resume requires --nonce, --gas-limit, --max-fee-per-gas, and --max-priority-fee-per-gas");
    }

    if (!input.rpcUrl) {
      throw new Error(
        "request resume requires --rpc-url or --rpc-url in runtime when execution options are provided",
      );
    }

    const provider = createJsonRpcProvider(input.rpcUrl, input.headers);
    const executeResult = await wallet.executeRequest(
      requestId,
      provider,
      input.envelopeOptions,
      input.waitForApproval ? { waitForApproval: input.waitForApproval } : {},
    );
    requestStateSnapshot = await policyClient.getRequest(requestId);
    await persistRequestJournal(policyClient, runtime, requestId);
    return {
      requestId,
      ...buildRequestRecoveryResult(requestStateSnapshot),
      ...executeResult,
      status: executeResult.status ?? executeResult.callbackStatus,
    };
  }

  if (recovery.nextAction === "tx callback-finality") {
    if (!input.hasFinality) {
      await persistRequestJournal(policyClient, runtime, requestId);
      return recovery;
    }

    const finalityStatus = input.finalityStatus;
    if (!finalityStatus || !input.finality) {
      throw new Error(
        "request resume requires --status and --block-number to submit finality callback",
      );
    }

    const request = {
      requestId,
      status: finalityStatus,
      blockNumber: input.finality.blockNumber,
      reason: input.finality.reason,
    };
    const finalityStatusResult = await wallet.submitTxFinality(request);
    requestStateSnapshot = await policyClient.getRequest(requestId);
    await persistRequestJournal(policyClient, runtime, requestId);
    return {
      ...buildRequestRecoveryResult(requestStateSnapshot),
      status: finalityStatusResult,
      finalityStatus: finalityStatusResult,
    };
  }

  if (input.requestStatusHash) {
    const txHashStatus = await wallet.submitTxHash(requestId, input.requestStatusHash);
    requestStateSnapshot = await policyClient.getRequest(requestId);
    await persistRequestJournal(policyClient, runtime, requestId);
    return {
      ...buildRequestRecoveryResult(requestStateSnapshot),
      requestId,
      status: txHashStatus,
      callbackStatus: txHashStatus,
    };
  }

  await persistRequestJournal(policyClient, runtime, requestId);
  return recovery;
}

function parseSendInput(argv, runtime) {
  const { values } = parseArgs({
    args: argv,
    options: {
      "chain-id": { type: "string" },
      token: { type: "string" },
      to: { type: "string" },
      amount: { type: "string" },
      explanation: { type: "string" },
      "dedup-key": { type: "string" },
      "wallet-id": { type: "string" },
      "wait-for-approval": { type: "boolean" },
      "approval-timeout-ms": { type: "string" },
      "approval-interval-ms": { type: "string" },
      "rpc-url": { type: "string" },
      header: { type: "string", multiple: true },
      nonce: { type: "string" },
      "gas-limit": { type: "string" },
      "max-fee-per-gas": { type: "string" },
      "max-priority-fee-per-gas": { type: "string" },
    },
  });

  if (!values["chain-id"] || !values.to || !values.amount || !values.explanation) {
    throw new Error("send requires --chain-id, --to, --amount, and --explanation");
  }

  const dedupKey = values["dedup-key"] ?? runtime.dedupKey;
  if (!dedupKey) {
    throw new Error("send requires --dedup-key");
  }

  const hasExecutionEnvelope = Boolean(
    values.nonce
      || values["gas-limit"]
      || values["max-fee-per-gas"]
      || values["max-priority-fee-per-gas"],
  );
  const envelopeOptions = hasExecutionEnvelope ? parseEnvelopeOptions(values) : {};
  const rpcUrl = values["rpc-url"] ?? runtime.rpcUrl;
  const headers = parseHeaders(values.header);
  const waitForApproval = values["wait-for-approval"]
    ? {
        timeoutMs: parseOptionalPositiveInteger(
          values["approval-timeout-ms"],
          "--approval-timeout-ms",
        ) ?? runtime.timeoutMs,
        intervalMs: parseOptionalPositiveInteger(
          values["approval-interval-ms"],
          "--approval-interval-ms",
        ) ?? runtime.pollIntervalMs,
      }
    : undefined;

  const hasExecutionOptions = Boolean(
    values["rpc-url"]
      || values.nonce
      || values["gas-limit"]
      || values["max-fee-per-gas"]
      || values["max-priority-fee-per-gas"]
      || values["wait-for-approval"]
      || values.header !== undefined,
  );

  return {
    request: {
      chainId: Number(values["chain-id"]),
      token: values.token,
      to: values.to,
      amount: values.amount,
      explanation: values.explanation,
      dedupKey,
      walletId: values["wallet-id"],
    },
    execution:
      hasExecutionOptions
        ? {
            rpcUrl,
            envelopeOptions,
            headers,
            waitForApproval,
          }
        : undefined,
  };
}

async function runSend(wallet, parsedInput) {
  const { request, execution } = parsedInput;
  const result = await wallet.send(request);
  const normalizedResult = {
    ...result,
    intentType: result.intentType ?? "Transfer",
  };

  if (!execution) {
    return normalizedResult;
  }

  if (!execution.rpcUrl) {
    throw new Error("send requires --rpc-url or --rpc-url in runtime when execution options are provided");
  }

  const provider = createJsonRpcProvider(execution.rpcUrl, execution.headers);
  const executeResult = await wallet.executeRequest(
    result.requestId,
    provider,
    execution.envelopeOptions,
    execution.waitForApproval ? { waitForApproval: execution.waitForApproval } : {},
  );

  return {
    ...normalizedResult,
    ...executeResult,
    status: executeResult.status ?? executeResult.callbackStatus ?? normalizedResult.status,
    broadcastTxHash: executeResult.broadcastTxHash ?? normalizedResult.broadcastTxHash,
  };
}

function parseTxCallbackHashInput(argv) {
  const { values } = parseArgs({
    args: argv,
    options: {
      "request-id": { type: "string" },
      "tx-hash": { type: "string" },
    },
  });

  if (!values["request-id"] || !values["tx-hash"]) {
    throw new Error("tx callback-hash requires --request-id and --tx-hash");
  }

  return {
    requestId: values["request-id"],
    txHash: values["tx-hash"],
  };
}

async function runTxCallbackHash(wallet, argv) {
  const input = parseTxCallbackHashInput(argv);
  const status = await wallet.submitTxHash(input.requestId, input.txHash);
  return {
    status,
    callbackStatus: status,
  };
}

function parseTxCallbackFinalityInput(argv) {
  const { values } = parseArgs({
    args: argv,
    options: {
      "request-id": { type: "string" },
      status: { type: "string" },
      "block-number": { type: "string" },
      reason: { type: "string" },
    },
  });

  if (!values["request-id"] || !values.status || !values["block-number"]) {
    throw new Error("tx callback-finality requires --request-id --status and --block-number");
  }

  return {
    requestId: values["request-id"],
    status: values.status,
    blockNumber: BigInt(values["block-number"]),
    reason: values.reason,
  };
}

async function runTxCallbackFinality(wallet, argv) {
  const input = parseTxCallbackFinalityInput(argv);
  const finalityStatus = await wallet.submitTxFinality(input);
  return {
    status: finalityStatus,
    finalityStatus,
  };
}

async function runRequestList(policyClient, wallet, input) {
  const walletInfo = await wallet.getWalletInfo();
  const walletId = input.walletId ?? walletInfo.walletId;
  if (input.walletId && input.walletId !== walletInfo.walletId) {
    throw new Error("request list resolved wallet id does not match --wallet-id");
  }

  const requestList = await policyClient.listWalletRequests(walletId);
  const items = input.dedupKey
      ? requestList.items.filter((request) => request.dedupKey === input.dedupKey)
      : requestList.items;

  return {
    walletId,
    total: requestList.total,
    filteredTotal: BigInt(items.length),
    dedupKey: input.dedupKey,
    items,
  };
}

function readErrorReasonCode(error) {
  if (error && typeof error === "object" && typeof error.reasonCode === "string") {
    return error.reasonCode;
  }

  const message = normalizeErrorMessage(error);
  const match = message.match(/Canister error \(([^)]+)\):/i);
  if (!match) {
    return undefined;
  }

  return match[1];
}

function isWalletResolutionError(error) {
  const normalized = normalizeReasonCode(readErrorReasonCode(error));
  if (
    normalized === "wallet_not_found" ||
    normalized === "agent_not_found" ||
    normalized === "agent_not_active" ||
    normalized === "user_not_found"
  ) {
    return true;
  }

  return /no wallet associated with this principal/i.test(normalizeErrorMessage(error));
}

function isAlreadyClaimedInviteError(error) {
  const normalized = normalizeReasonCode(readErrorReasonCode(error));
  if (
    normalized === "invite_already_claimed" ||
    normalized === "signup_invite_already_claimed"
  ) {
    return true;
  }

  return /already claimed/i.test(normalizeErrorMessage(error));
}

async function createAuthWallet(sdk, runtime, options = {}) {
  return sdk.AgentWallet.create(
    buildWalletConfig(runtime, {
      includeInviteEnv: false,
      ...options,
    }),
  );
}

async function readAuthStatusResult(sdk, runtime) {
  try {
    const wallet = await createAuthWallet(sdk, runtime);
    const info = await wallet.getWalletInfo();

    return {
      onboarded: true,
      principal: info.principal,
      walletId: info.walletId,
      evmAddress: info.evmAddress,
      canisterId: runtime.canisterId,
      host: runtime.host,
      walletResolution: {
        status: "Resolved",
      },
    };
  } catch (error) {
    if (!isWalletResolutionError(error)) {
      throw error;
    }

    const reasonCode = readErrorReasonCode(error);
    return {
      onboarded: false,
      canisterId: runtime.canisterId,
      host: runtime.host,
      walletResolution: {
        status: "Unresolved",
        ...(reasonCode ? { reasonCode } : {}),
        message: normalizeErrorMessage(error),
      },
    };
  }
}

async function runAuthStatus(sdk, _argv, runtime) {
  return readAuthStatusResult(sdk, runtime);
}

async function runAuthClaim(sdk, argv, runtime) {
  const { values } = parseArgs({
    args: argv,
    options: {
      invite: { type: "string" },
    },
  });

  if (!values.invite) {
    throw new Error("auth claim requires --invite");
  }

  if (typeof sdk.parseInviteUrl !== "function") {
    throw new Error("SDK does not expose parseInviteUrl");
  }

  const parsedInvite = sdk.parseInviteUrl(values.invite);
  const statusBefore = await readAuthStatusResult(sdk, runtime);
  if (statusBefore.onboarded) {
    return {
      principal: statusBefore.principal,
      walletId: statusBefore.walletId,
      evmAddress: statusBefore.evmAddress,
      canisterId: statusBefore.canisterId,
      host: statusBefore.host,
      onboarding: {
        claimedInvite: false,
        inviteId: parsedInvite.inviteId,
      },
    };
  }

  try {
    const wallet = await createAuthWallet(sdk, runtime, {
      inviteUrl: values.invite,
      inviteId: parsedInvite.inviteId,
      inviteSecret: parsedInvite.inviteSecret,
    });
    const info = await wallet.getWalletInfo();

    return {
      principal: info.principal,
      walletId: info.walletId,
      evmAddress: info.evmAddress,
      canisterId: runtime.canisterId,
      host: runtime.host,
      onboarding: {
        claimedInvite: true,
        inviteId: parsedInvite.inviteId,
      },
    };
  } catch (error) {
    if (!isAlreadyClaimedInviteError(error)) {
      throw error;
    }

    const statusAfter = await readAuthStatusResult(sdk, runtime);
    if (!statusAfter.onboarded) {
      throw error;
    }

    return {
      principal: statusAfter.principal,
      walletId: statusAfter.walletId,
      evmAddress: statusAfter.evmAddress,
      canisterId: statusAfter.canisterId,
      host: statusAfter.host,
      onboarding: {
        claimedInvite: false,
        inviteId: parsedInvite.inviteId,
      },
    };
  }
}

async function runCreatePolicy(policyClient, runtime, argv) {
  assertPolicyMutationProfile("policy create", runtime);

  const { values } = parseArgs({
    args: argv,
    options: {
      "owner-id": { type: "string" },
      "chain-type": { type: "string" },
      spec: { type: "string" },
    },
  });

  if (!values["owner-id"] || !values.spec) {
    throw new Error("policy create requires --owner-id and --spec");
  }

  const spec = parseJsonPayload(values.spec, "--spec");
  const result = await policyClient.createPolicy({
    ownerId: values["owner-id"],
    chainType: values["chain-type"] ?? "Evm",
    spec,
  });

  return result;
}

async function runSimulatePolicy(policyClient, argv) {
  const { values } = parseArgs({
    args: argv,
    options: {
      "policy-ids": { type: "string" },
      method: { type: "string" },
      intent: { type: "string" },
    },
  });

  if (!values.method || !values.intent) {
    throw new Error("policy simulate requires --method and --intent");
  }

  const policyIds = parsePolicyIdsInput(values["policy-ids"]);
  const intent = parseJsonPayload(values.intent, "--intent");

  const result = await policyClient.simulatePolicyDecision({
    policyIds,
    method: values.method,
    intent,
  });

  return result;
}

async function runPolicyChangeSubmit(policyClient, runtime, argv) {
  assertPolicyMutationProfile("policy change-submit", runtime);

  const { values } = parseArgs({
    args: argv,
    options: {
      "policy-id": { type: "string" },
      "base-version": { type: "string" },
      "proposed-spec": { type: "string" },
      explanation: { type: "string" },
    },
  });

  if (
    !values["policy-id"] ||
    !values["base-version"] ||
    !values["proposed-spec"] ||
    !values.explanation
  ) {
    throw new Error(
      "policy change-submit requires --policy-id, --base-version, --proposed-spec, and --explanation",
    );
  }

  const proposedSpec = parseJsonPayload(values["proposed-spec"], "--proposed-spec");
  const baseVersion = parsePositiveInteger(values["base-version"], "--base-version");

  const result = await policyClient.submitPolicyChange({
    policyId: values["policy-id"],
    baseVersion,
    proposedSpec,
    explanation: values.explanation,
  });

  return result;
}

async function runPolicyChangeDecide(policyClient, runtime, argv) {
  assertPolicyMutationProfile("policy change-decide", runtime);

  const { values } = parseArgs({
    args: argv,
    options: {
      "change-id": { type: "string" },
      decision: { type: "string" },
    },
  });

  if (!values["change-id"] || !values.decision) {
    throw new Error("policy change-decide requires --change-id and --decision");
  }

  const decision = parsePolicyDecisionInput(values.decision);
  const result = await policyClient.approvePolicyChange(values["change-id"], decision);

  return result;
}

export async function runCli(argv = process.argv.slice(2)) {
  const resolvedRuntime = await resolveCliRuntime(argv);
  return runCliWithRuntime(resolvedRuntime.commandArgv, resolvedRuntime.runtime);
}

const SUPPORTED_COMMANDS = new Set([
  "auth",
  "wallet",
  "x402",
  "policy",
  "send",
  "transfer",
  "approve",
  "call",
  "tx",
  "sign-tx",
  "send-raw",
  "request",
  "info",
]);

export async function runCliWithRuntime(commandArgv, runtime, options = {}) {
  const command = commandArgv[0];
  const args = commandArgv.slice(1);
  if (!command) {
    throw new Error(
      "Usage: agent-wallet-cli.mjs <auth claim|auth status|wallet show|wallet balance|x402 pay|policy create|policy simulate|policy change-submit|policy change-decide|send|transfer|approve|call|tx submit-network|tx sign|tx send-raw|tx callback-hash|tx callback-finality|request list|get|wait|resume|info> [options]",
    );
  }

  if (command === "auth") {
    const subcommand = commandArgv[1];
    const authArgs = commandArgv.slice(2);
    const loadSdkFn = options.loadSdk ?? loadSdk;
    const sdk = await loadSdkFn();

    if (subcommand === "claim") {
      return {
        command: resolveCommandId(command, subcommand),
        result: await runAuthClaim(sdk, authArgs, runtime),
      };
    }

    if (subcommand === "status") {
      return {
        command: resolveCommandId(command, subcommand),
        result: await runAuthStatus(sdk, authArgs, runtime),
      };
    }

    throw new Error("auth requires subcommand <claim|status>");
  }

  if (command === "wallet") {
    const subcommand = commandArgv[1];
    const walletArgs = commandArgv.slice(2);

    if (subcommand === "show") {
      const input = parseWalletShowInput(walletArgs);
      const context = await loadCommandContext(command, runtime, {
        loadSdk: options.loadSdk,
      });
      const { wallet } = context;

      return {
        command: resolveCommandId(command, subcommand),
        result: await runWalletShow(wallet, input),
      };
    }

    if (subcommand === "balance") {
      const input = parseWalletBalanceInput(walletArgs, runtime);
      const context = await loadCommandContext(command, runtime, {
        loadSdk: options.loadSdk,
      });
      const { wallet } = context;

      return {
        command: resolveCommandId(command, subcommand),
        result: await runWalletBalance(wallet, input),
      };
    }

    throw new Error("wallet requires subcommand <show|balance>");
  }

  if (command === "policy") {
    const policySubcommand = commandArgv[1];
    const policyArgs = commandArgv.slice(2);

    if (
      ![
        "create",
        "simulate",
        "change-submit",
        "change-decide",
      ].includes(policySubcommand)
    ) {
      throw new Error("Unknown command: policy");
    }

    const context = await loadCommandContext(command, runtime, {
      loadSdk: options.loadSdk,
    });
    const { policyClient } = context;

    if (policySubcommand === "create") {
      return {
        command: resolveCommandId(command, policySubcommand),
        result: await runCreatePolicy(policyClient, runtime, policyArgs),
      };
    }

    if (policySubcommand === "simulate") {
      return {
        command: resolveCommandId(command, policySubcommand),
        result: await runSimulatePolicy(policyClient, policyArgs),
      };
    }

    if (policySubcommand === "change-submit") {
      return {
        command: resolveCommandId(command, policySubcommand),
        result: await runPolicyChangeSubmit(policyClient, runtime, policyArgs),
      };
    }

    if (policySubcommand === "change-decide") {
      return {
        command: resolveCommandId(command, policySubcommand),
        result: await runPolicyChangeDecide(policyClient, runtime, policyArgs),
      };
    }
  }

  if (command === "x402") {
    const subcommand = commandArgv[1];
    const x402Args = commandArgv.slice(2);

    if (subcommand === "pay") {
      const input = parseX402PayInput(x402Args, runtime);
      const context = await loadCommandContext(command, runtime, {
        loadSdk: options.loadSdk,
      });
      const { wallet } = context;

      return {
        command: resolveCommandId(command, subcommand),
        result: await runX402Pay(wallet, input),
      };
    }

    throw new Error("x402 requires subcommand <pay>");
  }

  if (command === "request") {
    const requestSubcommand = commandArgv[1];
    const requestArgs = commandArgv.slice(2);
    const context = await loadCommandContext(command, runtime, {
      loadSdk: options.loadSdk,
    });

    if (requestSubcommand === "list") {
      const input = parseRequestListInput(requestArgs, runtime);
      return {
        command: resolveCommandId(command, requestSubcommand),
        result: await runRequestList(context.policyClient, context.wallet, input),
      };
    }

    if (requestSubcommand === "get") {
      const input = parseRequestReferenceInput(requestArgs, runtime, { commandLabel: "request get" });
      return {
        command: resolveCommandId(command, requestSubcommand),
        result: await runRequestGet(context.policyClient, context.wallet, runtime, input),
      };
    }

    if (requestSubcommand === "wait") {
      const input = parseRequestReferenceInput(requestArgs, runtime, { commandLabel: "request wait" });
      return {
        command: resolveCommandId(command, requestSubcommand),
        result: await runRequestWait(context.policyClient, context.wallet, runtime, input),
      };
    }

    if (requestSubcommand === "resume") {
      const input = parseRequestResumeInput(requestArgs, runtime, { required: false });
      return {
        command: resolveCommandId(command, requestSubcommand),
        result: await runRequestResume(context, input, runtime),
      };
    }

    throw new Error("request requires subcommand <list|get|wait|resume>");
  }

  if (command === "send") {
    const parsedSend = parseSendInput(args, runtime);
    const context = await loadCommandContext(command, runtime, {
      loadSdk: options.loadSdk,
    });
    return {
      command: resolveCommandId(command),
      result: await runSend(context.wallet, parsedSend),
    };
  }

  if (command === "tx") {
    const txSubcommand = commandArgv[1];
    const txArgs = commandArgv.slice(2);
    const context = await loadCommandContext(command, runtime, {
      loadSdk: options.loadSdk,
    });

    if (txSubcommand === "submit-network") {
      return {
        command: resolveCommandId(command, txSubcommand),
        result: await runExecute(context.wallet, txArgs, runtime),
      };
    }

    if (txSubcommand === "sign") {
      return {
        command: resolveCommandId(command, txSubcommand),
        result: await runSignTx(context.wallet, txArgs),
      };
    }

    if (txSubcommand === "send-raw") {
      return {
        command: resolveCommandId(command, txSubcommand),
        result: await runSendRaw(context.wallet, txArgs, runtime),
      };
    }

    if (txSubcommand === "callback-hash") {
      return {
        command: resolveCommandId(command, txSubcommand),
        result: await runTxCallbackHash(context.wallet, txArgs),
      };
    }

    if (txSubcommand === "callback-finality") {
      return {
        command: resolveCommandId(command, txSubcommand),
        result: await runTxCallbackFinality(context.wallet, txArgs),
      };
    }

    throw new Error(
      "tx requires subcommand <submit-network|sign|send-raw|callback-hash|callback-finality>",
    );
  }

  if (!SUPPORTED_COMMANDS.has(command)) {
    throw new Error(`Unknown command: ${command}`);
  }

  const context = await loadCommandContext(command, runtime, {
    loadSdk: options.loadSdk,
  });
  const { wallet } = context;

  if (command === "transfer") {
    return {
      command: resolveCommandId(command),
      result: await runTransfer(wallet, args, runtime),
    };
  }

  if (command === "approve") {
    return {
      command: resolveCommandId(command),
      result: await runApprove(wallet, args, runtime),
    };
  }

  if (command === "call") {
    return {
      command: resolveCommandId(command),
      result: await runContractCall(wallet, args, runtime),
    };
  }

  if (command === "sign-tx") {
    return {
      command: resolveCommandId(command),
      result: await runSignTx(wallet, args),
    };
  }

  if (command === "send-raw") {
    return {
      command: resolveCommandId(command),
      result: await runSendRaw(wallet, args, runtime),
    };
  }

  if (command === "info") {
    return {
      command: resolveCommandId(command),
      result: await runInfo(wallet),
    };
  }

  throw new Error(`Unknown command: ${command}`);
}

export async function main(argv = process.argv.slice(2)) {
  let traceId = `trc_${randomUUID()}`;
  let command = resolveCommandId(undefined);

  try {
    const parsedGlobalFlags = parseGlobalCliFlags(argv);
    if (parsedGlobalFlags.globalFlags.traceId) {
      traceId = parsedGlobalFlags.globalFlags.traceId;
    }
    command = resolveCommandIdFromArgv(parsedGlobalFlags.commandArgv);

    const resolvedRuntime = await resolveCliRuntime(argv, { parsedGlobalFlags });
    traceId = resolvedRuntime.runtime.traceId ?? traceId;
    command = resolveCommandIdFromArgv(resolvedRuntime.commandArgv);

    const response = await runCliWithRuntime(
      resolvedRuntime.commandArgv,
      resolvedRuntime.runtime,
    );
    writeStdoutJson(buildSuccessEnvelope(response.command, traceId, response.result));
    return CLI_EXIT_CODES.success;
  } catch (error) {
    const errorEnvelope = buildErrorEnvelope(command, traceId, error);
    writeStderrJson(errorEnvelope);
    return resolveFailureExitCode(error, errorEnvelope);
  }
}

function isDirectExecution(moduleUrl, entryFilePath) {
  if (!entryFilePath) {
    return false;
  }

  const resolveRealPath = (filePath) => {
    const absolutePath = path.resolve(filePath);
    try {
      return realpathSync(absolutePath);
    } catch {
      return absolutePath;
    }
  };

  const modulePath = resolveRealPath(fileURLToPath(moduleUrl));
  const entryPath = resolveRealPath(entryFilePath);
  return modulePath === entryPath;
}

if (isDirectExecution(import.meta.url, process.argv[1])) {
  main().then((exitCode) => {
    if (exitCode !== 0) {
      process.exit(exitCode);
    }
  });
}
