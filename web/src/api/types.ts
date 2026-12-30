import type { components } from './schema.d.ts';

type S = components['schemas'];

export type Document = S['Document'];
export type ReadingPosition = S['ReadingPosition'];
export type Highlight = S['Highlight'];
export type KindleBook = S['KindleBook'];
export type KindleBookResult = S['KindleBookResult'];
export type KindleHighlight = S['KindleHighlight'];
export type SyncKindleBookRequest = S['SyncKindleBookRequest'];
export type ReturnBookRequest = S['ReturnBookRequest'];
export type Subscription = S['Subscription'];
export type FeedRule = S['FeedRule'];
export type FeedRules = S['FeedRules'];
export type Anchor = S['Anchor'];
export type Change = S['Change'];
export type Location = S['Location'];
export type HighlightColor = S['HighlightColor'];
export type User = S['User'];
export type ApiToken = S['ApiToken'];
export type FilePage = S['FilePage'];
export type DocumentPages = S['DocumentPages'];
export type SearchHit = S['SearchHit'];
export type SearchScope = S['SearchScope'];
export type SnippetPart = S['SnippetPart'];
export type OpmlResult = S['OpmlResult'];
export type FeedCandidate = S['FeedCandidate'];
export type Mailbox = S['Mailbox'];
export type ErrorCode = S['ErrorCode'];
export type ContentState = S['ContentState'];

export type SaveDocumentRequest = S['SaveDocumentRequest'];
export type PatchDocumentRequest = S['PatchDocumentRequest'];
export type CreateHighlightRequest = S['CreateHighlightRequest'];
export type PatchHighlightRequest = S['PatchHighlightRequest'];
export type SubscribeRequest = S['SubscribeRequest'];
export type PatchSubscriptionRequest = S['PatchSubscriptionRequest'];
export type MarkSeenRequest = S['MarkSeenRequest'];

export const COLORS: readonly HighlightColor[] = ['yellow', 'green', 'blue', 'pink'];
export const PLACES: readonly Location[] = ['inbox', 'later', 'archive', 'feed'];
