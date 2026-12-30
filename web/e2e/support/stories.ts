/** A matching headline appears on either side of an unrelated article in publication order. */
export const publications = ['Harbor', 'Times', 'Star'];

export function storyFeed(base: string, name: string): string {
  const index = publications.indexOf(name);
  if (index < 0) throw new Error('Unknown story feed');
  const title = 'How the new train service will change the north coast';
  const heading = name === 'Times' ? 'The fisheries reopen' : name === 'Star' ? title.toUpperCase() : title;
  const body = `<p>The report from ${name}.</p><p>${'The coast remains quiet just before the arrival of the train. '.repeat(18)}</p>`;
  const published = new Date(Date.now() - (index + 1) * 3_600_000).toUTCString();
  return `<rss version="2.0"><channel><title>${name}</title><link>${base}/</link>
    <item><title>${heading}</title><link>${base}/${name}/1</link><guid>${name}-story</guid>
    <pubDate>${published}</pubDate><description><![CDATA[${body}]]></description></item>
  </channel></rss>`;
}
