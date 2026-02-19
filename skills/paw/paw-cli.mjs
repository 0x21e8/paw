#!/usr/bin/env node

import { runCanonicalCliWrapper } from "../../paw-sdk/skill/canonical-cli-wrapper.mjs";

const exitCode = await runCanonicalCliWrapper(import.meta.url, process.argv.slice(2));
if (exitCode !== 0) {
  process.exit(exitCode);
}
