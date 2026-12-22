(function () {
  try {
    var p = JSON.parse(localStorage.getItem('doppio.reading') || '{}');
    var r = document.documentElement;
    if (p.theme === 'light' || p.theme === 'dark') r.dataset.theme = p.theme;
    if (p.size) r.dataset.size = p.size;
    if (p.width) r.dataset.width = p.width;
  } catch (e) {}
})();
