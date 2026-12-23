/** Where Amazon keeps the notebook of each country's readers. */
export const SITES = [
  ['https://read.amazon.com', 'amazon.com'],
  ['https://read.amazon.com.au', 'amazon.com.au'],
  ['https://read.amazon.com.br', 'amazon.com.br'],
  ['https://read.amazon.ca', 'amazon.ca'],
  ['https://read.amazon.co.jp', 'amazon.co.jp'],
  ['https://read.amazon.co.uk', 'amazon.co.uk'],
  ['https://lesen.amazon.de', 'amazon.de'],
  ['https://leer.amazon.es', 'amazon.es'],
  ['https://lire.amazon.fr', 'amazon.fr'],
  ['https://read.amazon.in', 'amazon.in'],
  ['https://leggi.amazon.it', 'amazon.it'],
  ['https://read.amazon.com.mx', 'amazon.com.mx'],
  ['https://lezen.amazon.nl', 'amazon.nl'],
] as const;

export type Site = (typeof SITES)[number][0];

export const notebookOf = (site: Site) => `${site}/notebook`;
