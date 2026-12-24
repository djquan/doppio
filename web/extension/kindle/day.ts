const LANGUAGES = ['en', 'de', 'es', 'fr', 'it', 'nl', 'pt', 'pl', 'sv', 'tr'];

const months = new Map(
  LANGUAGES.flatMap((language) => {
    const { format } = new Intl.DateTimeFormat(language, { month: 'long', day: 'numeric', timeZone: 'UTC' });
    return Array.from({ length: 12 }, (_, month) => [wordsIn(format(Date.UTC(2024, month, 9)))[0] ?? '', month] as const);
  }),
);

function wordsIn(text: string): string[] {
  return (text.toLowerCase().match(/\p{L}+/gu) ?? []).filter((word) => word !== 'de');
}

/**
 * Noon of a day as Amazon writes it, such as "Sunday October 24, 2021" or "2021年10月24日日曜日".
 * Null for one in a language that is not known here.
 */
export function dayOf(text: string): number | null {
  const asian = /(\d{4})\s*[年년]\s*(\d{1,2})\s*[月월]\s*(\d{1,2})/.exec(text);
  const year = asian?.[1] ?? /\b\d{4}\b/.exec(text)?.[0];
  const day = asian?.[3] ?? /(?<!\d)\d{1,2}(?!\d)/.exec(text)?.[0];
  const month = asian ? Number(asian[2]) - 1 : wordsIn(text).map((word) => months.get(word)).find((m) => m !== undefined);
  if (!year || !day || month === undefined) return null;
  const at = new Date(Date.UTC(Number(year), month, Number(day), 12));
  return at.getUTCMonth() === month ? at.getTime() : null;
}
