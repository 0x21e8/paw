function printError(error) {
  const message = error instanceof Error ? error.message : String(error);
  process.stdout.write(`${JSON.stringify({ error: message })}\n`);
}

async function loadCanonicalCli(callerModuleUrl) {
  const candidates = [
    () => import("@paw/sdk/cli"),
    () => import(new URL("../dist/src/paw-cli.js", callerModuleUrl).href),
    () => import(new URL("../../paw-sdk/dist/src/paw-cli.js", callerModuleUrl).href),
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
    "Unable to load canonical PAW CLI. Install @paw/sdk or build paw-sdk/dist.",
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
