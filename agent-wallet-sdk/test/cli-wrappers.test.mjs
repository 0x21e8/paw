import test from "node:test";
import assert from "node:assert/strict";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { access, readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";

const testDir = path.dirname(fileURLToPath(import.meta.url));
const sdkRoot = path.resolve(testDir, "..");
const repoRoot = path.resolve(sdkRoot, "..");
const canonicalCliPath = path.join(sdkRoot, "dist/src/agent-wallet-cli.js");
const sharedWrapperPath = path.join(sdkRoot, "skill/canonical-cli-wrapper.mjs");
const wrapperCliPaths = [
  path.join(sdkRoot, "skill/agent-wallet-cli.mjs"),
  path.join(repoRoot, "skills/agent-wallet/agent-wallet-cli.mjs"),
];

function runCli(cliPath, args = []) {
  return spawnSync(process.execPath, [cliPath, ...args], {
    cwd: sdkRoot,
    encoding: "utf8",
    env: process.env,
  });
}

function assertParity(canonicalResult, candidateResult, label) {
  assert.equal(
    candidateResult.status,
    canonicalResult.status,
    `${label}: exit status must match canonical`,
  );
  assert.equal(
    candidateResult.signal,
    canonicalResult.signal,
    `${label}: termination signal must match canonical`,
  );
  assert.equal(normalizeOutput(candidateResult.stdout), normalizeOutput(canonicalResult.stdout), `${label}: stdout must match canonical`);
  assert.equal(normalizeOutput(candidateResult.stderr), normalizeOutput(canonicalResult.stderr), `${label}: stderr must match canonical`);
}

function normalizeOutput(text) {
  if (!text) {
    return text;
  }

  const trimmed = text.trim();
  if (!trimmed) {
    return text;
  }

  try {
    const parsed = JSON.parse(trimmed);
    if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
      const normalized = { ...parsed };
      delete normalized.traceId;
      delete normalized.timestamp;
      return JSON.stringify(normalized);
    }
  } catch {
    // Non-JSON output is compared as-is.
  }

  return text;
}

function assertWrapperParityForArgs(args, label) {
  const canonical = runCli(canonicalCliPath, args);

  for (const wrapperCliPath of wrapperCliPaths) {
    const wrapper = runCli(wrapperCliPath, args);
    assertParity(canonical, wrapper, `${label} via ${wrapperCliPath}`);
  }
}

test("package.json exposes canonical agent-wallet binary", async () => {
  const packageJson = JSON.parse(
    await readFile(path.join(sdkRoot, "package.json"), "utf8"),
  );

  assert.equal(packageJson.bin?.["agent-wallet"], "./dist/src/agent-wallet-cli.js");
});

test("canonical CLI entrypoint is emitted in dist", async () => {
  await access(canonicalCliPath);
});

test("wrapper entrypoints delegate to a shared SDK shim module", async () => {
  await access(sharedWrapperPath);

  const sdkWrapperSource = await readFile(wrapperCliPaths[0], "utf8");
  const repoWrapperSource = await readFile(wrapperCliPaths[1], "utf8");
  assert.match(sdkWrapperSource, /canonical-cli-wrapper\.mjs/);
  assert.match(repoWrapperSource, /canonical-cli-wrapper\.mjs/);
});

test("wrapper shims preserve no-arg usage parity with canonical CLI", () => {
  const canonical = runCli(canonicalCliPath);
  assert.notEqual(canonical.status, 0, "expected canonical no-arg invocation to fail");

  for (const wrapperCliPath of wrapperCliPaths) {
    const wrapper = runCli(wrapperCliPath);
    assertParity(canonical, wrapper, wrapperCliPath);
  }
});

test("wrapper shims preserve draft command parity with canonical CLI", () => {
  const args = [
    "draft",
    "--text",
    "allow transfers up to 1 ether to 0x1111111111111111111111111111111111111111",
  ];
  const canonical = runCli(canonicalCliPath, args);
  for (const wrapperCliPath of wrapperCliPaths) {
    const wrapper = runCli(wrapperCliPath, args);
    assertParity(canonical, wrapper, wrapperCliPath);
  }
});

test("wrapper shims preserve parity for PRD command families", () => {
  const cases = [
    {
      label: "auth claim",
      args: ["auth", "claim"],
    },
    {
      label: "wallet show",
      args: ["wallet", "show", "--unexpected"],
    },
    {
      label: "send",
      args: ["send"],
    },
    {
      label: "x402 pay",
      args: ["x402", "pay"],
    },
  ];

  for (const { label, args } of cases) {
    assertWrapperParityForArgs(args, label);
  }
});
