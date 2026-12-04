// Applies the saved (or system) colour scheme before first paint so the
// page doesn't flash light-then-dark. Kept as an external file because the
// site's Content-Security-Policy disallows inline scripts.
(function () {
    try {
        var saved = localStorage.getItem('kom-theme');
        var dark = saved === 'dark' || (saved !== 'light' && window.matchMedia('(prefers-color-scheme: dark)').matches);
        document.documentElement.setAttribute('data-theme', dark ? 'dark' : 'light');
    } catch (e) {
        // Storage unavailable: fall back to the stylesheet default.
    }
})();
