import test from "node:test";
import assert from "node:assert/strict";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { access, mkdir, mkdtemp, readFile, rm } from "node:fs/promises";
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

function runCommand(command, args, options = {}) {
  return spawnSync(command, args, {
    encoding: "utf8",
    ...options,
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
  assert.equal(packageJson.scripts?.prepack, "npm run build");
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

test("wrapper shims preserve unsupported command parity with canonical CLI", () => {
  const unsupportedCommands = [
    ["draft"],
    ["policy", "activate"],
    ["policy", "bind"],
  ];

  for (const args of unsupportedCommands) {
    const canonical = runCli(canonicalCliPath, args);
    for (const wrapperCliPath of wrapperCliPaths) {
      const wrapper = runCli(wrapperCliPath, args);
      assertParity(canonical, wrapper, wrapperCliPath);
    }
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

test("installed package exposes runnable agent-wallet binary", async () => {
  const tempRoot = await mkdtemp(path.join(os.tmpdir(), "agent-wallet-cli-pack-"));
  const packDir = path.join(tempRoot, "pack");
  const installDir = path.join(tempRoot, "install");
  const npmCacheDir = path.join(tempRoot, "npm-cache");
  const npmEnv = {
    ...process.env,
    npm_config_cache: npmCacheDir,
  };

  try {
    await mkdir(packDir, { recursive: true });
    await mkdir(installDir, { recursive: true });
    await mkdir(npmCacheDir, { recursive: true });

    const packResult = runCommand(
      "npm",
      ["pack", "--json", "--pack-destination", packDir],
      { cwd: sdkRoot, env: npmEnv },
    );
    assert.equal(
      packResult.status,
      0,
      `npm pack failed:\nstdout:\n${packResult.stdout}\nstderr:\n${packResult.stderr}`,
    );

    const packManifest = JSON.parse(packResult.stdout);
    assert.equal(Array.isArray(packManifest), true);
    assert.equal(packManifest.length, 1);
    const tarballPath = path.join(packDir, packManifest[0].filename);

    const initResult = runCommand("npm", ["init", "-y"], {
      cwd: installDir,
      env: npmEnv,
    });
    assert.equal(
      initResult.status,
      0,
      `npm init failed:\nstdout:\n${initResult.stdout}\nstderr:\n${initResult.stderr}`,
    );

    const installResult = runCommand("npm", ["install", "--no-audit", "--no-fund", tarballPath], {
      cwd: installDir,
      env: npmEnv,
    });
    assert.equal(
      installResult.status,
      0,
      `npm install failed:\nstdout:\n${installResult.stdout}\nstderr:\n${installResult.stderr}`,
    );

    const packagedBinary = path.join(installDir, "node_modules/.bin/agent-wallet");
    const cliResult = runCommand(packagedBinary, [], { cwd: installDir });
    assert.notEqual(cliResult.status, 0, "expected no-arg usage failure");
    assert.match(cliResult.stderr, /"schemaVersion":"aw-cli.v1"/);
  } finally {
    await rm(tempRoot, { recursive: true, force: true });
  }
});
