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
  /** The same for requests that make the server visit a site, which it gives up on after 20 s. */
  visiting: number;
}
const PATIENCE: Patience = { quiet: 15_000, visiting: 60_000 };

const visitsSites = (req: Request) =>
  (req.method === 'PUT' || req.method === 'POST') && /^\/api\/v1\/(subscriptions\/|opml)/.test(new URL(req.url).pathname);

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

    wait(visitsSites(req) ? patience.visiting : patience.quiet);
    try {
      const res = await new Promise<Response>((ok, fail) => {
        onGone(() => fail(gone.signal.reason));
        fetchImpl(req, { signal: gone.signal }).then(ok, fail);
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

export interface ApiFailure {
  status: number | 'network';
  code?: ErrorCode;
  message: string;
  retryAfterMs?: number;
}

export type Result<T> = { ok: true; data: T } | { ok: false; failure: ApiFailure };

interface Raw {
  data?: unknown;
  error?: unknown;
  response: Response;
}

/** Fold openapi-fetch's two shapes, and a thrown network error, into one. */
export async function settle<T>(call: Promise<Raw>): Promise<Result<T>> {
  let raw: Raw;
  try {
    raw = await call;
  } catch {
    return { ok: false, failure: { status: 'network', message: 'You are offline, or the server cannot be reached.' } };
  }
  if (raw.response.ok) return { ok: true, data: raw.data as T };
  const err = raw.error as { error?: { code?: ErrorCode; message?: string } } | undefined;
  const header = raw.response.headers.get('retry-after');
  const seconds = header ? Number(header) : NaN;
  return {
    ok: false,
    failure: {
      status: raw.response.status,
      code: err?.error?.code,
      message: err?.error?.message ?? `The server answered ${raw.response.status}.`,
      retryAfterMs: Number.isFinite(seconds) ? seconds * 1000 : undefined,
    },
  };
}
