# Doppio web design

## Idea

A double shot is two streams from one basket. The reader is one spout. What you keep is the
other. They run side by side and are the same size.

- On a wide screen, a highlight's quote and note sit in the margin, level with the passage.
- Without that space the same margin is a sheet, on a phone at the bottom edge.
- The icon draws the idea: one bowl, two spouts, one stream porcelain and one yellow ink.

## Color

Everything is quiet except the four highlight inks, which are the only saturated colors.

| Token | Light | Dark |
| --- | --- | --- |
| ground | porcelain `#F2F5F4` | roast brown `#1F1815` |
| ink | near-black green | porcelain |
| enamel (accent, active state) | bottle green `#12463D` | pale green |
| steel (secondary text) | steel grey | warm grey |
| inks | yellow, green, blue, pink | the same hues, deeper as a wash |

Contrast is checked by `src/styles/contrast.test.ts`, which parses `tokens.css` and asserts
WCAG AA for text pairs and for body text on each ink, in both themes.

## Type

Literata (variable, with italics) for article text and quotes. Schibsted Grotesk for every
piece of interface. Both are bundled through Fontsource, so nothing loads from a third party.

## Layout

The article fills the space it has, and what is left goes to the list it came from.

| Window | Navigation | List and article |
| --- | --- | --- |
| under 640 px wide (phones, a closed foldable) | tabs at the bottom | one at a time |
| from 640 px (a foldable upright, a phone on its side) | rail | one at a time |
| from 800 px wide and 480 px high (an open foldable, a tablet, a laptop) | rail, from 1200 px a sidebar | side by side |

- The rules are in `src/app/layout.svelte.ts` and the panes in `src/ui/Panes.svelte`. The list,
  the search or the highlights stay beside the article they opened, and scroll by themselves.
- `[` hides the list, and a sidebar then shrinks to a rail.
- Half folded like a book, the two panes keep off the hinge (`horizontal-viewport-segments`).
- The text grows a little with its pane, and the column is a number of text sizes wide
  (`--measure`). A person picks both under "Aa", up to the full width.
- Folding, turning, resizing and another text size keep the line that was a third down the screen.
- On a touch screen or in a narrow pane the article's buttons are at the bottom, near the thumb.
  They leave while reading on and come back when scrolling back. With a mouse they are on top.
- Targets are at least 44 px on a touch screen, and bars respect the safe-area insets.
- Lists are dense: title, excerpt, site and age, and the picture of the article if it has one.
- Unseen items have a small square marker and a heavier title. Seen items are regular weight.

## Behavior that shapes the look

- A list never reshuffles under the reader. New items wait behind "N new items. Show". Items
  moved away stay as a row with an Undo.
- Moving, archiving and marking read always say what happened and offer Undo.
- Undo restores everything the action changed, so an unread article that was moved is unread again.
- With a mouse, a row's actions wait behind its date and take its place on hover and on focus.
- Someone who was here before sees their library at once. The network is asked afterwards.
- The reader says why a body is missing or partial: still being fetched, failed, or not on this
  device. Only a failed fetch offers "Try again". The messages are in `src/reader/notice.ts`.
- A shared link opens a filled in save and never saves by itself. It stays in the address until
  the dialog closes, so it survives a sign in.
- All tabs share one session. When someone else signs in, every tab follows, and nothing is sent
  or stored for the wrong person. See `src/app/identity.ts`.
- A book from Kindle has no text here. Its page is the highlights themselves in the order of the
  book, with cover and author on top. It is in no list, so it has no buttons to move it.
- Empty states say what to do next.
- Motion is limited to short fades and the sheet. `prefers-reduced-motion` removes it.
- Focus is always visible. Every keyboard shortcut is in one table (`src/app/keys.ts`) that
  also renders the help dialog.

## Not used

Cream and terracotta, card grids, uppercase eyebrow labels, middle-dot metadata strings,
arrows on links, em dashes anywhere, and any CSS framework or component library.

## Deviations from the plan

- Highlights use wrapped `mark` elements, not the CSS Custom Highlight API. Marks can take
  focus and clicks, and print. The cost is that painting splits text nodes, so anchors are
  always computed against `textContent` offsets and painting never changes that string.
- Notes sit in the margin only when the space beside the text is at least 224 px wide. Otherwise
  they are a sheet, so the text never gives up width for them.
- Content Security Policy is `script-src 'self'; style-src 'self'`, set as a meta tag until
  the server sends the header. Nothing in the app needs `unsafe-inline`.
