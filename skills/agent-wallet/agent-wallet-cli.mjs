#!/usr/bin/env node

async function loadCanonicalCli() {
  const candidates = [
    () => import("@agent-wallet/sdk/cli"),
    () => import(new URL("../dist/src/agent-wallet-cli.js", import.meta.url).href),
    () => import(new URL("../../agent-wallet-sdk/dist/src/agent-wallet-cli.js", import.meta.url).href),
  ];

  for (const load of candidates) {
    try {
      const cli = await load();
      if (typeof cli.main === "function") {
        return cli;
      }
    } catch {
      // Continue through fallbacks.
    }
  }

  throw new Error(
    "Unable to load canonical agent-wallet CLI. Install @agent-wallet/sdk or build agent-wallet-sdk/dist.",
  );
}

function printError(error) {
  const message = error instanceof Error ? error.message : String(error);
  process.stdout.write(`${JSON.stringify({ error: message })}\n`);
}

try {
  const cli = await loadCanonicalCli();
  const exitCode = await cli.main(process.argv.slice(2));
  if (exitCode !== 0) {
    process.exit(exitCode);
  }
} catch (error) {
  printError(error);
  process.exit(1);
}
