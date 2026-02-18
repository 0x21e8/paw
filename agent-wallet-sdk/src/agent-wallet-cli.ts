#!/usr/bin/env node

// @ts-nocheck
import * as util from "node:util";
import path from "node:path";
import { pathToFileURL } from "node:url";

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

function printJson(value) {
  process.stdout.write(`${JSON.stringify(value)}\n`);
}

function errorToJson(error) {
  const out = {
    error: error instanceof Error ? error.message : String(error),
  };

  if (error && typeof error === "object") {
    if ("decision" in error) {
      out.policyDecision = error.decision;
    }
    if ("explain" in error) {
      out.explain = error.explain;
    }
    if ("requestId" in error) {
      out.requestId = error.requestId;
    }
  }

  return out;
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

  printJson({
    status: response.status,
    headers: Object.fromEntries(response.headers.entries()),
    body: await response.text(),
  });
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

  printJson(result);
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

  printJson(result);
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

  printJson(result);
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
  printJson(result);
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

  printJson({
    txHash,
  });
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

  printJson(result);
}

async function runInfo(wallet) {
  const info = await wallet.getWalletInfo();
  printJson(info);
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

  printJson(sdk.draftPolicyFromNaturalLanguage(values.text));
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

  printJson(result);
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

  printJson(result);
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
  printJson(result);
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

  printJson(result);
}

export async function runCli(argv = process.argv.slice(2)) {
  const command = argv[0];
  const commandArgs = argv.slice(1);

  if (!command) {
    throw new Error(
      "Usage: agent-wallet-cli.mjs <fetch|transfer|approve|call|sign-tx|send-raw|execute|info|draft|simulate|create|activate|bind> [options]",
    );
  }

  const context = await loadCommandContext(command);

  if (command === "draft") {
    await runDraft(context.sdk, commandArgs);
    return;
  }

  const { wallet } = context;
  const policyClient = context.policyClient;

  if (command === "fetch") {
    await runFetch(wallet, commandArgs);
    return;
  }

  if (command === "transfer") {
    await runTransfer(wallet, commandArgs);
    return;
  }

  if (command === "approve") {
    await runApprove(wallet, commandArgs);
    return;
  }

  if (command === "call") {
    await runContractCall(wallet, commandArgs);
    return;
  }

  if (command === "sign-tx") {
    await runSignTx(wallet, commandArgs);
    return;
  }

  if (command === "send-raw") {
    await runSendRaw(wallet, commandArgs);
    return;
  }

  if (command === "execute") {
    await runExecute(wallet, commandArgs);
    return;
  }

  if (command === "info") {
    await runInfo(wallet);
    return;
  }

  if (command === "create") {
    await runCreatePolicy(policyClient, commandArgs);
    return;
  }

  if (command === "simulate") {
    await runSimulatePolicy(policyClient, commandArgs);
    return;
  }

  if (command === "activate") {
    await runActivatePolicy(policyClient, commandArgs);
    return;
  }

  if (command === "bind") {
    await runBindPolicy(policyClient, commandArgs);
    return;
  }

  throw new Error(`Unknown command: ${command}`);
}

export async function main(argv = process.argv.slice(2)) {
  try {
    await runCli(argv);
    return 0;
  } catch (error) {
    printJson(errorToJson(error));
    return 1;
  }
}

function isDirectExecution(moduleUrl, entryFilePath) {
  if (!entryFilePath) {
    return false;
  }

  return moduleUrl === pathToFileURL(path.resolve(entryFilePath)).href;
}

if (isDirectExecution(import.meta.url, process.argv[1])) {
  main().then((exitCode) => {
    if (exitCode !== 0) {
      process.exit(exitCode);
    }
  });
}
