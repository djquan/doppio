import type { PatchDocumentRequest } from '../api/types.ts';
import { uuidv7 } from './uuid.ts';

export type TagChange = { before: string[]; tags: string[] };

export const tagIn = (text: string) => text.trim().toLowerCase().replace(/\s+/g, '-');

export const tagPatch = ({ before, tags }: TagChange) => ({ tags, tag_edit: { before, id: uuidv7() } });

/** Apply only the differences the editor saw. Older outbox entries still replace the list. */
export function applyTags(current: string[], patch: Pick<PatchDocumentRequest, 'tags' | 'tag_edit'>): string[] {
  const { tags, tag_edit: edit } = patch;
  if (!tags) return current;
  if (!edit) return tags;
  const kept = current.filter((tag) => !edit.before.includes(tag) || tags.includes(tag));
  const added = tags.filter((tag) => !edit.before.includes(tag) && !current.includes(tag));
  return [...kept, ...added];
}
