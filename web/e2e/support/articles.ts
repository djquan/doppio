export interface Seeded {
  url: string;
  title: string;
  location: 'inbox' | 'later' | 'archive';
  tags?: string[];
  html: string;
  highlights?: { quote: string; color: 'yellow' | 'green' | 'blue' | 'pink'; note?: string; tags?: string[] }[];
}

const slow = `
<p>Most software gets faster every year and feels slower every year. The reason is not the hardware. It is that each screen waits for a network that is almost always there, and sometimes is not, and the sometimes is where people notice.</p>
<h2>The wait is a choice</h2>
<p>When a list appears only after a request returns, the designer has decided that the person should wait for the server. That is a defensible choice for a bank balance. It is a poor one for a reading list, which is a thing you already have.</p>
<p>A local copy turns the question around. The screen shows what is here, now, and the network becomes a courier that brings news when it can. Nothing about the interface needs to know whether the courier is on the road.</p>
<blockquote><p>A reader that only works online is a website with a nicer font.</p></blockquote>
<h2>What it costs</h2>
<p>The price is honesty about disagreement. Two devices will sometimes change the same thing, and one of them must give way. The simplest rule that people accept is that the last person to act wins, field by field, by the time they acted and not by the time the phone found a signal.</p>
<ul>
<li>Show the change at once, then send it.</li>
<li>Keep every unsent change until the server has taken it.</li>
<li>When the server refuses something for good, say so and show the truth again.</li>
</ul>
<p>None of this is exotic. It is a list of promises, and each one can be tested by pulling a cable out of the wall.</p>
<h2>Where it pays off</h2>
<p>The first time you open a saved article on a train with no signal and it simply opens, the design has paid for itself. Every later decision, from how images are cached to how long the cache lasts, is in service of that moment.</p>
`;

const shot = `
<p>A double shot is not twice the coffee in the same cup. It is two streams from one basket, pulled together so that the pour takes the same time as a single and the result is stronger for it.</p>
<h2>One basket, two spouts</h2>
<p>The portafilter holds a single bed of ground coffee. Water crosses it under pressure and gathers under the basket, where the floor funnels it toward the spouts. Each spout carries half of the flow. If the bed is even, the two streams match in color and speed, and a barista can read the whole preparation from them.</p>
<p>The streams start dark and thick, then lighten to the color of honey as the soluble parts run out. The moment they blonde is the moment to stop.</p>
<h2>Reading the pour</h2>
<p>Uneven streams point to an uneven bed. A stream that races ahead of its twin means water found an easy way through. The fix is in the grind and in the tamp, never in the cup.</p>
<ol>
<li>Dose the same weight every time.</li>
<li>Level the bed before pressing.</li>
<li>Press straight down, once.</li>
<li>Watch the first ten seconds.</li>
</ol>
<p>People who learn this tend to start noticing the same pattern elsewhere: one input, two outputs, and the quality showing in how well they match.</p>
`;

const margins = `
<p>Marginalia is the habit of writing in the edges of a page. Readers have done it for as long as there have been books to write in, and the reasons have hardly changed.</p>
<h2>Why the margin</h2>
<p>A note in the margin sits level with the line that caused it. You do not have to say which sentence you mean, because the page already says it. Later, when you come back, the note brings the sentence with it.</p>
<p>Digital tools usually take the opposite approach. They collect highlights in a separate place, away from the text, and the connection survives only as a link. It works, and it loses something: the sense that the reading and the keeping happened together.</p>
<h2>A better arrangement</h2>
<p>If the notes stay beside their passages, an article you have read looks different from one you have not. It is fuller. The margin shows where you slowed down, what you doubted and what you wanted to remember, and a glance across the page is enough to see how much of it you took in.</p>
<blockquote><p>You can tell how closely someone read a book by how crowded its margins are.</p></blockquote>
<p>On a narrow screen there is no room beside the text, so the margin becomes a sheet that you pull up when you want it. The notes are the same. Only the place changes.</p>
`;

const feeds = `
<p>Feeds are the quiet part of the web. A site publishes a list of what is new, in a plain format, and anyone can subscribe without asking permission or handing over an address.</p>
<h2>A short history</h2>
<p>The format has changed names more often than it has changed shape. Whatever it is called, the contract is the same: a title, a link, a date, and a body that may be the whole text or only a teaser.</p>
<p>Teasers are the awkward case. A reader that shows only the teaser sends you back to the site, which is the thing you were trying to avoid. A better one fetches the page, extracts the article, and shows that instead, keeping the feed text as a fallback when the page cannot be reached.</p>
<h2>Keeping up without keeping score</h2>
<p>An unread count is a debt, and it grows when you look away. A calmer design shows what is new since you last looked and lets older things fade. Nothing is lost, but nothing nags.</p>
`;

const small = (title: string, body: string) => `<p>${body}</p><p>${title} is short on purpose. It exists to show a list with a few different kinds of rows in it.</p>`;

export const ARTICLES: Seeded[] = [
  {
    url: 'https://example.org/essays/slow-software',
    title: 'The case for slow software that works offline',
    location: 'inbox',
    tags: ['design'],
    html: slow,
    highlights: [
      { quote: 'The screen shows what is here, now, and the network becomes a courier that brings news when it can.', color: 'yellow', note: 'This is the whole architecture in one sentence.', tags: ['sync'] },
      { quote: 'A reader that only works online is a website with a nicer font.', color: 'pink', note: 'Use this line in the readme.' },
      { quote: 'the last person to act wins, field by field', color: 'blue' },
      { quote: 'It is a list of promises, and each one can be tested by pulling a cable out of the wall.', color: 'green', tags: ['testing'] },
    ],
  },
  {
    url: 'https://coffee.example.net/double-shot',
    title: 'One basket, two spouts: how a double shot is pulled',
    location: 'inbox',
    tags: ['coffee'],
    html: shot,
    highlights: [
      { quote: 'two streams from one basket', color: 'yellow', note: 'Name of the app.' },
      { quote: 'Uneven streams point to an uneven bed.', color: 'green' },
    ],
  },
  {
    url: 'https://notes.example.com/marginalia',
    title: 'Marginalia, or why the best notes sit beside the text',
    location: 'later',
    tags: ['reading'],
    html: margins,
    highlights: [
      { quote: 'A note in the margin sits level with the line that caused it.', color: 'yellow', note: 'The point of the margin view.' },
      { quote: 'It is fuller.', color: 'pink' },
      { quote: 'On a narrow screen there is no room beside the text, so the margin becomes a sheet that you pull up when you want it.', color: 'blue', note: 'And this is the phone version.', tags: ['design'] },
    ],
  },
  {
    url: 'https://blog.example.io/feeds-quietly',
    title: 'Feeds, quietly: following sites without keeping score',
    location: 'later',
    html: feeds,
    highlights: [{ quote: 'An unread count is a debt, and it grows when you look away.', color: 'green' }],
  },
  { url: 'https://example.com/a-short-one', title: 'A short note about short notes', location: 'inbox', html: small('This note', 'Brevity is a kindness to the reader and a discipline for the writer.') },
  { url: 'https://example.com/archive-1', title: 'Notes on keeping a commonplace book', location: 'archive', html: small('This one', 'Writers have copied out passages they liked for centuries.') },
];
