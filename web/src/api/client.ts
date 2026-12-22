import createClient from 'openapi-fetch';
import type { ErrorCode } from './types.ts';
import type { paths } from './schema.d.ts';

export type Api = ReturnType<typeof createClient<paths>>;
export const API_PREFIX = '/api/v1';

export function createApi(fetchImpl: typeof fetch, base: string): Api {
  return createClient<paths>({ baseUrl: base, fetch: (req) => fetchImpl(req) });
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
