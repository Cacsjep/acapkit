// Before the first paint: the theme the user chose, or the system's.
(function () {
  var t = null;
  try { t = localStorage.getItem('acapkit.theme'); } catch (e) { /* storage is off */ }
  if (!t && window.matchMedia && matchMedia('(prefers-color-scheme: light)').matches) t = 'light';
  if (t === 'light') document.documentElement.setAttribute('data-theme', 'light');
})();
