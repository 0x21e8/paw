function printError(error) {
  const message = error instanceof Error ? error.message : String(error);
  process.stdout.write(`${JSON.stringify({ error: message })}\n`);
}

async function loadCanonicalCli(callerModuleUrl) {
  const candidates = [
    () => import("@agent-wallet/sdk/cli"),
    () => import(new URL("../dist/src/agent-wallet-cli.js", callerModuleUrl).href),
    () => import(new URL("../../agent-wallet-sdk/dist/src/agent-wallet-cli.js", callerModuleUrl).href),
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

export async function runCanonicalCliWrapper(callerModuleUrl, argv = process.argv.slice(2)) {
  try {
    const cli = await loadCanonicalCli(callerModuleUrl);
    return await cli.main(argv);
  } catch (error) {
    printError(error);
    return 1;
  }
}
