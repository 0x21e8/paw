#!/usr/bin/env node

import { parseArgs } from "node:util";

async function loadSdk() {
  try {
    return await import("@agent-wallet/sdk");
  } catch {
    // Keep local repo workflows functional before package publication.
  }

  const candidates = [
    new URL("../dist/src/index.js", import.meta.url),
    new URL("../../agent-wallet-sdk/dist/src/index.js", import.meta.url),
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

function requiredEnv(name) {
  const value = process.env[name];
  if (!value) {
    throw new Error(`Missing required environment variable: ${name}`);
  }
  return value;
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

async function createWallet() {
  const { AgentWallet } = await loadSdk();

  return AgentWallet.create({
    canisterId: requiredEnv("AGENT_WALLET_CANISTER_ID"),
    host: process.env.ICP_HOST ?? "https://icp-api.io",
    identityPath: process.env.AGENT_WALLET_IDENTITY_PATH ?? "./agent-identity.pem",
    inviteId: process.env.AGENT_WALLET_INVITE_ID,
    inviteSecret: process.env.AGENT_WALLET_INVITE_SECRET,
    defaultFacilitatorUrl: process.env.X402_FACILITATOR_URL,
  });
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

async function runInfo(wallet) {
  const info = await wallet.getWalletInfo();
  printJson(info);
}

async function main() {
  const command = process.argv[2];

  if (!command) {
    throw new Error("Usage: agent-wallet-cli.mjs <fetch|transfer|approve|call|info> [options]");
  }

  const wallet = await createWallet();

  if (command === "fetch") {
    await runFetch(wallet, process.argv.slice(3));
    return;
  }

  if (command === "transfer") {
    await runTransfer(wallet, process.argv.slice(3));
    return;
  }

  if (command === "approve") {
    await runApprove(wallet, process.argv.slice(3));
    return;
  }

  if (command === "call") {
    await runContractCall(wallet, process.argv.slice(3));
    return;
  }

  if (command === "info") {
    await runInfo(wallet);
    return;
  }

  throw new Error(`Unknown command: ${command}`);
}

main().catch((error) => {
  printJson(errorToJson(error));
  process.exit(1);
});
