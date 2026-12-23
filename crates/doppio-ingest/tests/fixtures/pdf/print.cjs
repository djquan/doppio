// Makes paper.pdf from paper.html: node print.cjs
const { chromium } = require(process.env.PLAYWRIGHT ?? 'playwright');
(async () => {
  const browser = await chromium.launch({ executablePath: process.env.CHROME ?? '/usr/bin/google-chrome' });
  const page = await browser.newPage();
  await page.goto(`file://${__dirname}/paper.html`);
  const small = 'font-size:8px;width:100%;text-align:center';
  await page.pdf({
    path: `${__dirname}/paper.pdf`,
    preferCSSPageSize: true,
    displayHeaderFooter: true,
    headerTemplate: `<div style="${small}">Journal of Careful Reading</div>`,
    footerTemplate: `<div style="${small}"><span class="pageNumber"></span></div>`,
  });
  await browser.close();
})();
