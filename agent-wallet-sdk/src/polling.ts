export async function sleep(ms: number): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, ms));
}

export async function pollUntil<T>(
  pollFn: () => Promise<T>,
  doneFn: (value: T) => boolean,
  opts: { timeoutMs: number; intervalMs: number },
): Promise<T | undefined> {
  const startedAt = Date.now();

  while (Date.now() - startedAt <= opts.timeoutMs) {
    const value = await pollFn();
    if (doneFn(value)) {
      return value;
    }

    await sleep(opts.intervalMs);
  }

  return undefined;
}
