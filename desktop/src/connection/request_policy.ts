/**
 * Bounded retries with jitter for idempotent requests only (GET/HEAD).
 * Prevents duplicate writes (such as double-starting a timer) from retry loops.
 */

export const SAFE_METHODS = new Set(['get', 'head']);

export interface RetryableError {
  status?: number;
  code?: string;
}

export function isRetryableTransportOrServer(error: RetryableError | null | undefined): boolean {
  if (!error) return false;
  if (error.code === 'TIMEOUT' || error.code === 'NETWORK' || error.code === 'ECONNRESET' || error.code === 'ETIMEDOUT') {
    return true;
  }
  if (error.status === undefined) return true;
  return error.status === 502 || error.status === 503 || error.status === 504;
}

export async function runWithIdempotentRetry<T>(
  method: string,
  operation: () => Promise<T>,
  options: { maxRetries?: number; baseDelayMs?: number; sleep?: (ms: number) => Promise<void> } = {},
): Promise<T> {
  const safe = SAFE_METHODS.has(method.toLowerCase());
  const maxRetries = safe ? (options.maxRetries ?? 3) : 0;
  const baseDelayMs = options.baseDelayMs ?? 300;
  const sleep = options.sleep ?? ((ms) => new Promise((resolve) => setTimeout(resolve, ms)));

  let attempt = 0;
  while (true) {
    try {
      return await operation();
    } catch (error) {
      const retryable = isRetryableTransportOrServer(error as RetryableError);
      if (!safe || !retryable || attempt >= maxRetries) throw error;
      attempt += 1;
      const delay = baseDelayMs * 2 ** (attempt - 1) + Math.floor(Math.random() * 150);
      await sleep(delay);
    }
  }
}
