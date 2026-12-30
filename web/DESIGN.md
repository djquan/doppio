# Doppio web design

## Reading and highlighting

Keep notes near their passages. On a wide screen a note sits beside the text. On a small screen the same information opens in a sheet. See the [desktop reader](../README.md#doppio) and [mobile web views](../README.md#read-and-highlight). See [how to refresh them](../CONTRIBUTING.md#refresh-readme-screenshots).

## Color

Everything is quiet except the four highlight inks, which are the only saturated colors.

| Token | Light | Dark |
| --- | --- | --- |
| ground | porcelain `#F2F5F4` | roast brown `#1F1815` |
| ink | `#0E1F1B` | `#EEF2F0` |
| enamel (accent, active state) | bottle green `#12463D` | pale green `#A8D5C2` |
| steel (secondary text) | `#4D5B58` | `#B1BAB7` |
| inks | yellow, green, blue, pink | the same hues, deeper as a wash |

Contrast is checked by `src/styles/contrast.test.ts`, which parses `tokens.css` and asserts
WCAG AA for text pairs and for body text on each ink, in both themes.

## Type

The web reader uses [Literata](../licenses/Literata-OFL.txt) for articles and quotes, including italics. Controls and labels use [Schibsted Grotesk](../licenses/SchibstedGrotesk-OFL.txt). Both fonts ship with the app through Fontsource. The extension uses Schibsted Grotesk. [The build plugin](scripts/licenses.ts) packages the corresponding notices.

## Layout

[The layout rules](src/app/layout.svelte.ts) choose navigation by viewport width. The [panes](src/ui/Panes.svelte) also depend on height. The widths below assume a 16 px browser font. Larger browser fonts increase each width threshold proportionally so the list and navigation leave room for reading.

| Width in CSS pixels | Navigation |
| --- | --- |
| Below 640 | Bottom tabs |
| 640 to 1199 | Icon rail |
| 1200 and above | Sidebar with feeds |

- When the viewport is at least 800 px wide and 480 px high, the article can sit beside its list, search results, or highlights. Each pane scrolls independently. Shorter windows show one pane at a time.
- Press `[` to hide or show the list beside the article. Hiding the list also collapses a sidebar to a rail.
- Half folded like a book, the two panes keep off the hinge (`horizontal-viewport-segments`).
- Scale the text with the pane. Set the column width relative to the text size with `--measure`. **Settings > Reading** offers text size and line length. The reader’s **Aa** menu also offers line length when space permits.
- Preserve the line one third down the screen when the device folds, rotates, resizes, or changes text size.
- For articles, put the toolbar at the bottom on touch screens and in narrow panes. Hide it as the reader scrolls down and bring it back on upward scroll. Use the top edge in wide panes with a mouse.
- Targets are at least 44 px on a touch screen, and bars respect the safe-area insets.
- Show the title, site, age, and thumbnail when available. Include the excerpt when space permits.
- Unseen items have a small square marker and a heavier title. Seen items are regular weight.

## Behavior that shapes the look

- A list never reshuffles under the reader. New items wait behind "N new items. Show". Items
  moved away stay as a row with an Undo.
- Moving, archiving, and marking read offer Undo. Restore the previous read state along with the previous location. Deleting an article also deletes its highlights. Confirm the deletion and clear the undo history.
- **Select articles** opens a checklist for the current list, with 50 rows at a time. Name how many will be selected when more are available. Keep a failed selection open for correction. Bulk actions offer Undo and leave existing tags, pins and newer changes alone. When pinning, distinguish articles waiting for text from those with no text to save.
- **Filter articles** narrows the current list, including new item counts, bulk selection and reader navigation. Show active filters with a clear action. In-progress articles use the same thresholds as the progress bars.
- Empty Search shows **Continue reading** first and **Pinned offline** below it. Show each title once. Label pins that are already in Continue reading. Hide both lists while searching or when the scope is Highlights.
- With a mouse, a row's actions wait behind its date and take its place on hover and on focus.
- Show the local library before waiting for the network.
- [Reader notices](src/reader/notice.ts) distinguish a pending download, a missing offline copy, a failed fetch, and content with no text. If storage is full, show downloaded content with an explicit warning that it is not saved offline. Keep the previous body visible when possible. Offer a retry for failed extraction or missing server text when the source supports it.
- A shared link opens a prefilled save dialog. Keep the link in the address through sign-in until the person confirms or cancels.
- All tabs share one session. Follow [identity changes](src/app/identity.ts) across tabs. Never send or store a change under the wrong account.
- A Kindle book shows its cover, author, and highlights in reading order. Omit the article location controls.
- Empty states say what to do next.
- Motion is limited to short fades and the sheet. `prefers-reduced-motion` removes it.
- Focus is always visible. Every keyboard shortcut is in one table (`src/app/keys.ts`) that
  also renders the help dialog.

## Not used

Cream and terracotta, card grids, uppercase eyebrow labels, middle-dot metadata strings,
arrows on links, em dashes anywhere, and any CSS framework or component library.

## Rendering and security

- The web reader wraps highlights in `mark` elements for focus, clicks, and printing. Splitting text nodes must preserve `textContent`. Count [anchor offsets](src/reader/anchor.ts) in UTF-16 code units. The extension uses CSS Custom Highlights on the original site so it can leave the site's text nodes alone.
- **Find in article** uses one temporary CSS highlight over the active match. Searching a passage must leave saved marks, selections and the reading position intact. A jump alone does not count as reading progress.
- Offer **Recovered highlights** in the reader only when this device holds copies. Show the destination, source title, quote and note before restoring. Prioritize matching titles and let the reader decide where the passage belongs.
- [Reader.svelte](src/ui/Reader.svelte) shows margin notes when half the difference between the reader width and the text column is at least 224 px. Otherwise, open the notes in a sheet. Keep the article column at the chosen width.
- [The server](../crates/doppio-server/src/http.rs) sends a Content Security Policy header. [The entry page](index.html) also sets a policy in a meta tag. The browser enforces both. Keep scripts and styles in same-origin files and avoid inline scripts and styles.
