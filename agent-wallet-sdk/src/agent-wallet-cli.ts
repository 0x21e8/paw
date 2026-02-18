#!/usr/bin/env node

// @ts-nocheck
import * as util from "node:util";
import path from "node:path";
import { realpathSync } from "node:fs";
import { fileURLToPath, pathToFileURL } from "node:url";
import { randomUUID } from "node:crypto";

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

function buildWalletConfig() {
  return {
    canisterId: process.env.AGENT_WALLET_CANISTER_ID,
    host: process.env.ICP_HOST ?? "https://icp-api.io",
    identityPath: process.env.AGENT_WALLET_IDENTITY_PATH ?? "./agent-identity.json",
    inviteUrl: process.env.AGENT_WALLET_INVITE_URL,
    inviteId: process.env.AGENT_WALLET_INVITE_ID,
    inviteSecret: process.env.AGENT_WALLET_INVITE_SECRET,
    defaultFacilitatorUrl: process.env.X402_FACILITATOR_URL,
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

async function loadCommandContext(command) {
  const sdk = await loadSdk();

  if (command === "draft") {
    return { sdk };
  }

  const wallet = await sdk.AgentWallet.create(buildWalletConfig());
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

function resolveCommandId(rawCommand) {
  if (!rawCommand) {
    return "unknown";
  }

  const commandMap = {
    fetch: "x402.pay",
    transfer: "send.transfer",
    approve: "send.approve",
    call: "send.call",
    "sign-tx": "tx.sign",
    "send-raw": "tx.send-raw",
    execute: "tx.submit-network",
    info: "wallet.show",
    draft: "policy.draft",
    create: "policy.create",
    simulate: "policy.simulate",
    activate: "policy.activate",
    bind: "policy.bind",
  };

  return commandMap[rawCommand] ?? rawCommand;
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
    message.includes("Unknown option --") ||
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
    reasonCodeIs(normalized, "execution_fee_cap_exceeded")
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

  if (/\bpreflight_|execution_invalid_|execution_fee_cap_exceeded\b/i.test(message)) {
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

async function runFetch(wallet, argv) {
  const { values } = parseArgs({
    args: argv,
    options: {
      url: { type: "string" },
      method: { type: "string" },
      body: { type: "string" },
      header: { type: "string", multiple: true },
      explanation: { type: "string" },
      "dedup-key": { type: "string" },
      "approval-timeout-ms": { type: "string" },
      "facilitator-url": { type: "string" },
    },
  });

  if (!values.url) {
    throw new Error("Missing required --url");
  }

  const response = await wallet.fetchWithPayment(
    values.url,
    {
      method: values.method,
      body: values.body,
      headers: parseHeaders(values.header),
    },
    {
      explanation: values.explanation,
      dedupKey: values["dedup-key"],
      approvalTimeoutMs: values["approval-timeout-ms"]
        ? Number(values["approval-timeout-ms"])
        : undefined,
      facilitatorUrl: values["facilitator-url"],
    },
  );

  return {
    status: response.status,
    headers: Object.fromEntries(response.headers.entries()),
    body: await response.text(),
  };
}

async function runTransfer(wallet, argv) {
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
    dedupKey: values["dedup-key"],
    walletId: values["wallet-id"],
  });

  return result;
}

async function runApprove(wallet, argv) {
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
    dedupKey: values["dedup-key"],
    walletId: values["wallet-id"],
  });

  return result;
}

async function runContractCall(wallet, argv) {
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
    dedupKey: values["dedup-key"],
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

async function runSendRaw(_wallet, argv) {
  const { values } = parseArgs({
    args: argv,
    options: {
      "rpc-url": { type: "string" },
      "raw-tx-hex": { type: "string" },
      header: { type: "string", multiple: true },
    },
  });

  if (!values["rpc-url"] || !values["raw-tx-hex"]) {
    throw new Error("send-raw requires --rpc-url and --raw-tx-hex");
  }

  const provider = createJsonRpcProvider(values["rpc-url"], parseHeaders(values.header));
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

async function runExecute(wallet, argv) {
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

  if (!values["request-id"] || !values["rpc-url"]) {
    throw new Error("execute requires --request-id and --rpc-url");
  }

  const envelopeOptions = parseEnvelopeOptions(values);
  const waitForApproval = values["wait-for-approval"]
    ? {
        timeoutMs: values["approval-timeout-ms"]
          ? Number(values["approval-timeout-ms"])
          : undefined,
        intervalMs: values["approval-interval-ms"]
          ? Number(values["approval-interval-ms"])
          : undefined,
      }
    : undefined;
  const shouldUseWaitObject =
    waitForApproval && (waitForApproval.timeoutMs !== undefined || waitForApproval.intervalMs !== undefined);
  const provider = createJsonRpcProvider(values["rpc-url"], parseHeaders(values.header));

  const result = await wallet.executeRequest(
    values["request-id"],
    provider,
    envelopeOptions,
    values["wait-for-approval"]
      ? {
          waitForApproval: shouldUseWaitObject ? waitForApproval : true,
        }
      : {},
  );

  return result;
}

async function runInfo(wallet) {
  const info = await wallet.getWalletInfo();
  return info;
}

async function runDraft(sdk, argv) {
  const { values } = parseArgs({
    args: argv,
    options: {
      text: { type: "string" },
    },
  });

  if (!values.text) {
    throw new Error("draft requires --text");
  }

  if (typeof sdk.draftPolicyFromNaturalLanguage !== "function") {
    throw new Error("SDK does not expose draftPolicyFromNaturalLanguage");
  }

  return sdk.draftPolicyFromNaturalLanguage(values.text);
}

async function runCreatePolicy(policyClient, argv) {
  const { values } = parseArgs({
    args: argv,
    options: {
      "owner-id": { type: "string" },
      "chain-type": { type: "string" },
      spec: { type: "string" },
    },
  });

  if (!values["owner-id"] || !values.spec) {
    throw new Error("create requires --owner-id and --spec");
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
    throw new Error("simulate requires --method and --intent");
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

async function runActivatePolicy(policyClient, argv) {
  const { values } = parseArgs({
    args: argv,
    options: {
      "policy-id": { type: "string" },
    },
  });

  if (!values["policy-id"]) {
    throw new Error("activate requires --policy-id");
  }

  const result = await policyClient.activatePolicy(values["policy-id"]);
  return result;
}

async function runBindPolicy(policyClient, argv) {
  const { values } = parseArgs({
    args: argv,
    options: {
      "wallet-id": { type: "string" },
      "policy-ids": { type: "string" },
    },
  });

  if (!values["wallet-id"]) {
    throw new Error("bind requires --wallet-id");
  }

  const policyIds = parsePolicyIdsInput(values["policy-ids"], { required: false });
  const result = await policyClient.setWalletPolicyBinding({
    walletId: values["wallet-id"],
    policyIds,
  });

  return result;
}

export async function runCli(argv = process.argv.slice(2)) {
  const command = argv[0];
  const commandArgs = argv.slice(1);
  const supportedCommands = new Set([
    "fetch",
    "transfer",
    "approve",
    "call",
    "sign-tx",
    "send-raw",
    "execute",
    "info",
    "draft",
    "create",
    "simulate",
    "activate",
    "bind",
  ]);

  if (!command) {
    throw new Error(
      "Usage: agent-wallet-cli.mjs <fetch|transfer|approve|call|sign-tx|send-raw|execute|info|draft|simulate|create|activate|bind> [options]",
    );
  }

  if (!supportedCommands.has(command)) {
    throw new Error(`Unknown command: ${command}`);
  }

  const context = await loadCommandContext(command);

  if (command === "draft") {
    return {
      command: resolveCommandId(command),
      result: await runDraft(context.sdk, commandArgs),
    };
  }

  const { wallet } = context;
  const policyClient = context.policyClient;

  if (command === "fetch") {
    return {
      command: resolveCommandId(command),
      result: await runFetch(wallet, commandArgs),
    };
  }

  if (command === "transfer") {
    return {
      command: resolveCommandId(command),
      result: await runTransfer(wallet, commandArgs),
    };
  }

  if (command === "approve") {
    return {
      command: resolveCommandId(command),
      result: await runApprove(wallet, commandArgs),
    };
  }

  if (command === "call") {
    return {
      command: resolveCommandId(command),
      result: await runContractCall(wallet, commandArgs),
    };
  }

  if (command === "sign-tx") {
    return {
      command: resolveCommandId(command),
      result: await runSignTx(wallet, commandArgs),
    };
  }

  if (command === "send-raw") {
    return {
      command: resolveCommandId(command),
      result: await runSendRaw(wallet, commandArgs),
    };
  }

  if (command === "execute") {
    return {
      command: resolveCommandId(command),
      result: await runExecute(wallet, commandArgs),
    };
  }

  if (command === "info") {
    return {
      command: resolveCommandId(command),
      result: await runInfo(wallet),
    };
  }

  if (command === "create") {
    return {
      command: resolveCommandId(command),
      result: await runCreatePolicy(policyClient, commandArgs),
    };
  }

  if (command === "simulate") {
    return {
      command: resolveCommandId(command),
      result: await runSimulatePolicy(policyClient, commandArgs),
    };
  }

  if (command === "activate") {
    return {
      command: resolveCommandId(command),
      result: await runActivatePolicy(policyClient, commandArgs),
    };
  }

  if (command === "bind") {
    return {
      command: resolveCommandId(command),
      result: await runBindPolicy(policyClient, commandArgs),
    };
  }

  throw new Error(`Unknown command: ${command}`);
}

export async function main(argv = process.argv.slice(2)) {
  const traceId = `trc_${randomUUID()}`;
  const command = resolveCommandId(argv[0]);

  try {
    const response = await runCli(argv);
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
