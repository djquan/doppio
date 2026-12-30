import type { Document, Location } from '../api/types.ts';
import { live } from '../app/live.svelte.ts';
import { go, listHere, route, setListHere } from '../app/router.ts';
import { app } from '../app/session.svelte.ts';
import { isFilter, matchesFilter, type ArticleFilter } from '../lib/filters.ts';
import { downloadedOrder, downloadedVersions, findDocuments, locationReader } from '../replica/queries.ts';
import type { Db } from '../replica/db.ts';

const PAGE = 60;
/** How many lists the way back may lead to. */
const LISTS = 20;
const KEPT = 'doppio.queue';

interface Kept {
  id: string;
  user: string;
  href: string;
  place: Location;
  seen?: boolean;
  filter?: ArticleFilter | null;
  order: string[];
  opened: string[];
  focused: string | null;
  limit: number;
  scroll: number;
}

/**
 * The list a person is working through. It stays while they read, so the next article is the one
 * below, and the way back leads to the same place in the same order.
 */
export class Queue {
  /** Null until the list was read. What arrives later waits until the person asks for it. */
  order = $state.raw<string[] | null>(null);
  /** Articles opened from here. They stay in the list of unseen articles, although they are seen now. */
  opened = $state.raw<ReadonlySet<string>>(new Set());
  focused = $state<string | null>(null);
  filter = $state.raw<ArticleFilter | null>(null);
  accepts = $derived(this.filter ? matchesFilter(this.filter) : null);
  /** How many rows are drawn. */
  limit = $state(PAGE);
  scroll = 0;

  constructor(
    readonly id: string,
    readonly user: string,
    readonly href: string,
    readonly place: Location,
    readonly seen?: boolean,
  ) {}

  /** Does an article belong in a fresh list? */
  matches(d: Document): boolean {
    return d.location === this.place && (this.seen === undefined || d.seen === this.seen);
  }

  /** Is an article that was in the list still shown? */
  shows(d: Document, downloads: ReadonlyMap<string, number> | undefined): boolean {
    if (this.accepts && !this.accepts(d, downloads)) return false;
    return this.matches(d) || (this.seen === false && d.location === this.place && this.opened.has(d.id));
  }

  filterBy(filter: ArticleFilter | null): void {
    this.filter = filter;
    this.focused = null;
    this.limit = PAGE;
    this.scroll = 0;
    scroller().scrollTo(0, 0);
  }

  open(id: string): void {
    this.focused = id;
    this.opened = new Set([...this.opened, id]);
  }

  /** The person marked these as seen, so nothing keeps them in the list. */
  release(ids: string[]): void {
    const gone = new Set(ids);
    this.opened = new Set([...this.opened].filter((id) => !gone.has(id)));
  }

  /** Put new articles on top. What left the list keeps its place, for when that is undone. */
  add(ids: string[]): void {
    this.order = [...new Set([...ids, ...(this.order ?? [])])];
  }

  /** A saved page that turned out to be here already has another id now. */
  rename(from: string, to: string): void {
    const now = (id: string) => (id === from ? to : id);
    if (this.order) this.order = [...new Set(this.order.map(now))];
    this.opened = new Set([...this.opened].map(now));
    if (this.focused === from) this.focused = to;
  }

  /** The article that is open belongs to the list however fresh that is. */
  start(order: string[], open?: string): void {
    this.order = order;
    this.opened = new Set(open && order.includes(open) ? [open] : []);
    this.limit = PAGE;
    this.scroll = 0;
  }

  /** Draw rows at least up to this one, and some after it. */
  reach(index: number): void {
    if (index >= this.limit - 10) this.limit = index + PAGE;
  }
}

const lists = new Map<string, Queue>();
/** The list on screen, or the one the open article is from. */
let current: Queue | null = null;
let made = 0;

function known(id: string | undefined): Queue | null {
  const queue = id === undefined ? undefined : lists.get(id);
  return queue && queue.user === app.user?.id ? queue : null;
}

function remember(queue: Queue): Queue {
  lists.set(queue.id, queue);
  for (const id of [...lists.keys()].slice(0, -LISTS)) lists.delete(id);
  return queue;
}

/** The list at this place in the history: the one the person left here, or a new one. */
export function queueAt(href: string, place: Location, seen?: boolean): Queue {
  const here = known(listHere());
  current = here?.href === href ? here : remember(new Queue(`${Date.now()}-${++made}`, app.user!.id, href, place, seen));
  setListHere(current.id);
  return current;
}

/** The list an open article was reached from, if there is one. */
export function queueOf(id: string): Queue | null {
  const queue = known(listHere()) ?? known(current?.id);
  current = queue?.order?.includes(id) ? queue : null;
  if (current) setListHere(current.id);
  return current;
}

export interface Neighbours {
  previous?: Document;
  next?: Document;
}

export async function neighbours(db: Db, queue: Queue, id: string): Promise<Neighbours> {
  const filtered = queue.filter?.downloaded;
  const order = filtered ? await downloadedOrder(db, queue.order ?? [], id) : queue.order ?? [];
  const at = order.indexOf(id);
  if (at < 0) return {};
  // Mostly the first one will do. Behind a long stretch of marked articles, look at more at a time.
  const look = async (ids: string[]) => {
    for (let from = 0, n = 1; from < ids.length; from += n, n = Math.min(512, n * 8)) {
      const docs = await findDocuments(db, ids.slice(from, from + n));
      const downloads = filtered ? await downloadedVersions(db, docs) : undefined;
      const hit = docs.find((d) => d && d.id !== id && queue.shows(d, downloads));
      if (hit) return hit;
    }
    return undefined;
  };
  const [previous, next] = await Promise.all([look(order.slice(0, at).reverse()), look(order.slice(at + 1))]);
  return { previous, next };
}

const besideArticle = () => document.querySelector('[data-pane]');
const scroller = () => besideArticle() ?? document.scrollingElement!;

/**
 * What a person saves themself goes on top at once, if they are working through that list. Returns
 * whether they see it there.
 */
export function addSaved(id: string, location: Location): boolean {
  if (current?.place !== location || !current.order) return false;
  const seen = scroller().scrollTop <= 0 && (route.get().name === 'list' || !!besideArticle());
  current.add([id]);
  return seen && !current.filter;
}

/** Go to what a person saved, at the top of its list. */
export function showSaved(id: string, location: Location): void {
  const at = route.get();
  const here = besideArticle() ? current?.place === location : at.name === 'list' && at.place === location;
  if (!here) return go(`#/${location}`);
  // A list that was come back to is from before the save.
  if (current?.order) {
    if (current.filter) current.filterBy(null);
    current.add([id]);
  }
  scroller().scrollTo(0, 0);
}

let refresher: (() => void) | null = null;
/** Read the list on screen again and go to its top. */
export function refreshList(): void {
  refresher?.();
  scroller().scrollTo(0, 0);
}

export interface QueueRows {
  readonly rows: Document[];
  /** How many articles belong here and are not shown yet. */
  readonly incoming: number;
  readonly ready: boolean;
}

/** The articles of a list, in the order they had when the person arrived. */
export function queueRows(
  queue: () => Queue,
  within: () => ((d: Document) => boolean) | null,
  order: (rows: Document[]) => Document[] = (rows) => rows,
): QueueRows {
  // Read anew once the first download is complete, so the list does not start with part of it.
  const source = $derived(app.status.ready ? queue() : null);
  const membersAt = locationReader();
  const found = live(
    () => source,
    async (r, q) => {
      if (!q) return { members: [], byId: new Map<string, Document>() };
      const members = await membersAt(r, q.place);
      const byId = new Map(members.map((d) => [d.id, d]));
      const away = (q.order ?? []).filter((id) => !byId.has(id));
      const docs = await findDocuments(r.db, away);
      docs.forEach((d, i) => {
        if (!d) return;
        byId.set(d.id, d);
        if (d.id !== away[i]) q.rename(away[i]!, d.id);
      });
      return { members, byId };
    },
    { members: [] as Document[], byId: new Map<string, Document>() },
  );
  const downloads = live(
    () => !!source?.filter?.downloaded,
    async (r, enabled) => enabled ? downloadedVersions(r.db) : undefined,
    undefined,
  );
  const ready = $derived(!!source && found.ready && within() !== null && (!source.filter?.downloaded || downloads.ready));
  const matching = $derived.by(() => {
    const q = queue();
    const inside = within();
    if (!ready || !inside) return [];
    const accepts = q.accepts;
    return found.value.members.filter((d) => q.matches(d) && inside(d) && (!accepts || accepts(d, downloads.value)));
  });
  const rows = $derived.by(() => {
    const q = queue();
    return (q.order ?? []).map((id) => found.value.byId.get(id)).filter((d): d is Document => !!d && q.shows(d, downloads.value));
  });
  const refresh = () => {
    const at = route.get();
    const open = at.name === 'read' ? at.id : undefined;
    const all = found.value.members.filter((d) => within()!(d) && (queue().matches(d) || d.id === open));
    queue().start(order(all).map((d) => d.id), open);
  };

  $effect(() => {
    if (!ready) return;
    if (queue().order === null) refresh();
    else if (rows.length === 0 && matching.length > 0) queue().add(order(matching).map((d) => d.id));
  });
  $effect(() => {
    refresher = refresh;
    return () => void (refresher === refresh && (refresher = null));
  });

  return {
    get rows() {
      return rows;
    },
    get incoming() {
      const shown = new Set(rows.map((d) => d.id));
      return matching.filter((d) => !shown.has(d.id)).length;
    },
    get ready() {
      return ready && queue().order !== null;
    },
  };
}

/** A page that is loaded again while an article is open still knows what comes next. */
function restore(): void {
  try {
    const kept = JSON.parse(sessionStorage.getItem(KEPT) ?? 'null') as Kept | null;
    sessionStorage.removeItem(KEPT);
    if (!kept || route.get().name !== 'read') return;
    const queue = new Queue(kept.id, kept.user, kept.href, kept.place, kept.seen);
    queue.start(kept.order);
    if (isFilter(kept.filter)) queue.filter = kept.filter;
    queue.opened = new Set(kept.opened);
    queue.focused = kept.focused;
    queue.limit = kept.limit;
    queue.scroll = kept.scroll;
    remember(queue);
  } catch (e) {
    console.warn('the list before the reload is not known any more', e);
  }
}

function keep(): void {
  if (!current?.order || route.get().name !== 'read') return;
  const { id, user, href, place, seen, filter, order, opened, focused, limit, scroll } = current;
  const kept: Kept = { id, user, href, place, seen, filter, order, opened: [...opened], focused, limit, scroll };
  try {
    sessionStorage.setItem(KEPT, JSON.stringify(kept));
  } catch {
    // Without room for it, the article opens without a list around it.
  }
}

restore();
addEventListener('pagehide', keep);
route.subscribe((r) => {
  if (r.name !== 'read' && r.name !== 'list' && r.name !== 'feed') current = null;
});
