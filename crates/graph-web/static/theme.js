(() => {
  const key = 'fractal-graph-browser-theme';
  const root = document.documentElement;
  try {
    const saved = localStorage.getItem(key);
    if (saved === 'light' || saved === 'dark') root.dataset.theme = saved;
  } catch { /* The theme still works when browser storage is unavailable. */ }

  document.addEventListener('DOMContentLoaded', () => {
    const toggle = document.getElementById('themeToggle');
    function render() {
      const dark = root.dataset.theme === 'dark';
      toggle.setAttribute('aria-pressed', String(dark));
      toggle.title = `Switch to ${dark ? 'light' : 'dark'} theme`;
    }
    toggle.addEventListener('click', () => {
      root.dataset.theme = root.dataset.theme === 'dark' ? 'light' : 'dark';
      try { localStorage.setItem(key, root.dataset.theme); } catch { /* Keep the in-tab choice. */ }
      render();
    });
    render();
  });
})();
