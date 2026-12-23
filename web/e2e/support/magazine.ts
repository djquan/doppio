import type { Document, Subscription } from '../../src/api/types.ts';
import { canonicalText, type Library } from './library.ts';

const HOUR = 3_600_000;

/** An image that the fixture draws. The size and the color are in its name. */
export const picture = (width: number, height: number, hue: number) => `/api/v1/images/drawn/${width}x${height}-${hue}`;

export const MAGAZINE = 'The Circuit - Full RSS for subscribers | The Circuit';

const HEADLINES: [title: string, excerpt: string, author: string, picture: [number, number] | null][] = [
  ['The quiet return of the desktop computer nobody asked for', 'Three small companies are betting that a box under the desk is the most radical gadget you can buy this winter.', 'Noor Haddad', [1600, 1067]],
  ['A city turned off its smart streetlights, and people noticed the stars', 'The contract ended, the servers went dark, and the council found out that darkness polls surprisingly well.', 'Eli Marchetti', [1600, 900]],
  ['Review: this $79 keyboard is better than it has any right to be', 'Good switches, a dull case and no app to install.', 'Tamsin Oyelaran', [1200, 1200]],
  ['Streaming prices are going up again in January', 'It is the fourth increase in three years, and the cheap plan now has twice as many ads.', 'Jonah Pike', null],
  ['Inside the lab that tests every charging cable you own', 'They plug, bend, burn and drown forty thousand cables a year. Most of them fail in the same boring way, and the reason is about half a cent.', 'Priya Raman', [1600, 900]],
  ['The best e-readers for reading in bed, on a train, or in the bath', 'We dropped five of them into a sink so that you do not have to.', 'Tamsin Oyelaran', [2000, 1000]],
  ['Foldable phones finally have a shape that makes sense', 'Shorter and wider when closed, almost square when open.', 'Noor Haddad', [900, 1200]],
  ['Regulators want every appliance to say how long it will get updates', 'A sticker on the box may soon tell you the date your refrigerator stops being smart.', 'Jonah Pike', [1600, 900]],
  ['What we lost when the scroll bar disappeared', 'A short history of the most useful eleven pixels in computing.', 'Ines Okafor', null],
  ['An orbital telescope took a picture of nothing, and it is spectacular', 'Astronomers pointed it at the emptiest patch of sky they could find.', 'Eli Marchetti', [2400, 1200]],
  ['The robot vacuum that maps your home will also sell you a sofa', 'The new terms of service are 14,000 words long. We read them.', 'Priya Raman', [1600, 1067]],
  ['How a two person studio made the game of the year in a spare room', 'No publisher, no crunch, one very patient landlord.', 'Mateus Lind', [1600, 900]],
];

const paragraph = [
  'The first thing you notice is the sound, or rather the lack of it. There is no fan, no chime, no little song when the lid comes up. You press a button that feels like a button, and a moment later there is a desktop with nothing on it.',
  'That emptiness is deliberate. The people who made it spent two years removing things, and they talk about each removal the way other companies talk about launches. Out went the assistant. Out went the account you had to make before you could type a letter.',
  'What is left is a machine that does what it did yesterday. It sounds like faint praise until you try to think of another one.',
  'Not everyone is convinced. Analysts point out that the market for computers like this one has been shrinking for a decade, and that nostalgia sells posters, not hardware. The founders have heard it before, and they have an answer ready: they do not need a big market, only a loyal one.',
  'I used it for three weeks. I wrote most of this article on it, and I kept waiting for the moment when I would miss something. It came on day nine, when I wanted to look up a word and had to stand up and fetch a dictionary.',
  'By the end I had stopped reaching for my phone while things loaded, because nothing loads. The habit simply had nowhere to live.',
];

const figure = (w: number, h: number, hue: number, caption: string) =>
  `<figure><img src="${picture(w, h, hue)}" width="${w}" height="${h}" alt=""><figcaption>${caption}</figcaption></figure>`;

function story(i: number, size: [number, number] | null): string {
  const p = (n: number) => `<p>${paragraph[(i + n) % paragraph.length]}</p>`;
  return [
    size && figure(size[0], size[1], (i * 47) % 360, 'It looks the same from every side, which is either lazy or brave. Photo by the author.'),
    p(0), p(1),
    '<h2>A box that minds its own business</h2>',
    p(2), p(3),
    '<blockquote><p>We kept asking what we could take away before somebody complained.</p></blockquote>',
    p(4),
    '<h3>The numbers</h3>',
    '<table><thead><tr><th>Model</th><th>Weight</th><th>Noise at idle</th><th>Price</th><th>Updates until</th></tr></thead><tbody><tr><td>Small</td><td>1.9 kg</td><td>0 dB</td><td>$649</td><td>2036</td></tr><tr><td>Not so small</td><td>3.4 kg</td><td>11 dB</td><td>$999</td><td>2038</td></tr></tbody></table>',
    '<ul><li>There is one cable, and it is included.</li><li>The case opens with your fingers.</li><li>Nothing on it glows.</li></ul>',
    '<pre><code>$ uptime\n 09:14:02 up 212 days,  3:41,  1 user,  load average: 0.02, 0.04, 0.01, and a line that is much longer than the column it sits in</code></pre>',
    p(5), p(3), p(0),
    figure(1200, 1500, (i * 47 + 160) % 360, 'The spare room where it was made.'),
    p(1), p(4),
  ].filter(Boolean).join('\n');
}

/** A feed like the ones people really follow: a clumsy name, long headlines and big photos. */
export function addMagazine({ sim, contents }: Library): { sub: string; first: string } {
  const sub = '01900000-0000-7000-8000-200000000000';
  const now = Date.now();
  const feed: Subscription = { id: sub, kind: 'feed', feed_url: 'https://circuit.example.com/rss/full', site_url: 'https://circuit.example.com', title: MAGAZINE, folder: null, problem: null, created_at: now - 9 * 24 * HOUR };
  sim.subscriptions.set(sub, { value: feed, rev: ++sim.rev, clocks: {} });
  const id = (i: number) => `01900000-0000-7000-8000-2${String(i + 1).padStart(11, '0')}`;
  for (let i = 0; i < 26; i++) {
    const [title, excerpt, author, size] = HEADLINES[i % HEADLINES.length]!;
    const html = story(i, size);
    const at = now - (i * 2.6 + 0.2) * HOUR;
    contents.set(id(i), { content_id: 1, html });
    const value: Document = {
      id: id(i), kind: 'article', source: 'feed', subscription_id: sub, url: `https://circuit.example.com/${i}`, title: i < HEADLINES.length ? title : `${title}, part ${Math.floor(i / HEADLINES.length) + 1}`,
      author, site_name: 'The Circuit', image_url: size && picture(size[0], size[1], (i * 47) % 360), excerpt, word_count: canonicalText(html).split(/\s+/).length,
      published_at: at, content_id: 1, content_state: 'ready', location: 'feed', seen: false, progress: 0, tags: [], sort_at: at,
    };
    sim.documents.set(value.id, { value, rev: ++sim.rev, clocks: {} });
  }
  return { sub, first: id(0) };
}
