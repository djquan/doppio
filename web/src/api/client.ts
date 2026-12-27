import createClient from 'openapi-fetch';
import type { ErrorCode } from './types.ts';
import type { paths } from './schema.d.ts';

export type Api = ReturnType<typeof createClient<paths>>;
export const API_PREFIX = '/api/v1';

export function createApi(fetchImpl: typeof fetch, base: string): Api {
  return createClient<paths>({ baseUrl: base, fetch: (req) => fetchImpl(req) });
}

export interface Patience {
  /** Milliseconds without a byte before a request counts as hung. */
  quiet: number;
  /** The same for requests that make the server visit a site or a mailbox. It gives up long before. */
  visiting: number;
  /** For a file on its way there, which the server then reads before it says a word. */
  sending: number;
}
const PATIENCE: Patience = { quiet: 15_000, visiting: 60_000, sending: 20 * 60_000 };

function patienceFor(req: Request, patience: Patience): number {
  if (req.method !== 'PUT' && req.method !== 'POST') return patience.quiet;
  const { pathname } = new URL(req.url);
  if (/^\/api\/v1\/documents\/[^/]+\/file$/.test(pathname)) return patience.sending;
  return /^\/api\/v1\/(subscriptions\/|opml|mailbox$)/.test(pathname) ? patience.visiting : patience.quiet;
}

/**
 * Give up on a request that goes quiet, before or during its body, or when `stop` fires. A slow
 * answer that keeps arriving is left alone, because a first sync over a weak signal can take
 * minutes. The timer fails the call itself and does not count on the abort reaching the fetch.
 */
export function withTimeout(fetchImpl: typeof fetch, patience: Patience = PATIENCE, stop?: AbortSignal): typeof fetch {
  return async (input, init) => {
    const req = new Request(input, init);
    const gone = new AbortController();
    const giveUp = () => gone.abort(new DOMException('Gave up on the server', 'AbortError'));
    let timer: ReturnType<typeof setTimeout> | undefined;
    const wait = (ms: number) => {
      clearTimeout(timer);
      timer = setTimeout(giveUp, ms);
    };
    const settled = () => {
      clearTimeout(timer);
      stop?.removeEventListener('abort', giveUp);
    };
    const onGone = (fn: () => void) => gone.signal.addEventListener('abort', fn, { once: true });
    onGone(settled);
    stop?.addEventListener('abort', giveUp);
    req.signal.addEventListener('abort', giveUp);
    if (stop?.aborted || req.signal.aborted) giveUp();
    gone.signal.throwIfAborted();

    wait(patienceFor(req, patience));
    try {
      const res = await new Promise<Response>((ok, fail) => {
        onGone(() => fail(gone.signal.reason));
        // A redirect could forward a password, a private page or a file to a different destination.
        fetchImpl(req, { signal: gone.signal, redirect: 'error' }).then(ok, fail);
      });
      // Chrome gives a 204 a body, but refuses to build one with a body.
      if (!res.body || [204, 205, 304].includes(res.status)) {
        settled();
        return res;
      }
      wait(patience.quiet);
      const watched = new TransformStream<Uint8Array<ArrayBuffer>, Uint8Array<ArrayBuffer>>({
        start: (out) => onGone(() => out.error(gone.signal.reason)),
        transform(chunk, out) {
          wait(patience.quiet);
          out.enqueue(chunk);
        },
        flush: settled,
      });
      return new Response(res.body.pipeThrough(watched), res);
    } catch (e) {
      settled();
      throw e;
    }
  };
}

/** `network` means Doppio did not answer. A page from a proxy or a hotel is no answer either. */
export type ApiFailure =
  | { status: 'network'; code?: undefined; message: string; retryAfterMs?: number }
  | { status: number; code: ErrorCode; message: string; retryAfterMs?: number };

export const isNotFound = (failure: ApiFailure): boolean => failure.status === 404 && failure.code === 'not_found';

export type Result<T> = { ok: true; data: T } | { ok: false; failure: ApiFailure };

type Field = 'string' | 'number' | 'boolean' | 'list';
/** What a real answer holds: nothing (a 204), a list, or an object with at least these fields. */
export type Expected = 'nothing' | 'list' | Record<string, Field>;

export const USER = { id: 'string', username: 'string' } as const;
export const STATUS = { setup_required: 'boolean' } as const;

const holds = (value: unknown, field: Field) => (field === 'list' ? Array.isArray(value) : typeof value === field);

function fits(response: Response, data: unknown, expected?: Expected): boolean {
  if (response.status === 204) return expected === undefined || expected === 'nothing';
  if (expected === 'nothing' || typeof data !== 'object' || data === null) return false;
  if (expected === undefined) return true;
  if (expected === 'list') return Array.isArray(data);
  return Object.entries(expected).every(([name, field]) => holds((data as Record<string, unknown>)[name], field));
}

interface Raw {
  data?: unknown;
  error?: unknown;
  response: Response;
}

/**
 * Fold openapi-fetch's two shapes, a thrown network error, and answers that are not Doppio's
 * into one. Only Doppio's own error, which has a code, can refuse a change or say a row is gone.
 */
export async function settle<T>(call: Promise<Raw>, expected?: Expected): Promise<Result<T>> {
  const unreachable = (retryAfterMs?: number): Result<T> => ({
    ok: false,
    failure: { status: 'network', message: 'You are offline, or the server cannot be reached.', retryAfterMs },
  });
  let raw: Raw;
  try {
    raw = await call;
  } catch {
    return unreachable();
  }
  const { response } = raw;
  if (response.ok) return fits(response, raw.data, expected) ? { ok: true, data: raw.data as T } : unreachable();
  const seconds = Number(response.headers.get('retry-after'));
  const retryAfterMs = seconds > 0 ? seconds * 1000 : undefined;
  const error = (raw.error as { error?: { code?: unknown; message?: unknown } } | null | undefined)?.error;
  if (typeof error?.code !== 'string') return unreachable(retryAfterMs);
  return {
    ok: false,
    failure: {
      status: response.status,
      code: error.code as ErrorCode,
      message: typeof error.message === 'string' ? error.message : `The server answered ${response.status}.`,
      retryAfterMs,
    },
  };
}
