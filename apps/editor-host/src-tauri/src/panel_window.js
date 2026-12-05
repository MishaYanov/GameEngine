// WebView2 shares protocol handlers across the opener and popup. Disable fetch
// before the panel is populated, including on a manual refresh of about:blank.
(() => {
    // The opener can receive its WindowProxy before Tauri injects metadata.
    // Let the original document capture the label even if the panel closes immediately.
    window.dispatchEvent(new Event('editor-panel-ready'));
    const protect = () => {
        if (!document.head) return false;
        if (!document.head.querySelector('meta[data-panel-policy]')) {
            const policy = document.createElement('meta');
            policy.dataset.panelPolicy = '';
            policy.httpEquiv = 'Content-Security-Policy';
            policy.content = "connect-src 'none'; script-src 'none'; frame-src 'none'; object-src 'none'; form-action 'none'; base-uri 'none'";
            document.head.prepend(policy);
        }
        return true;
    };
    if (protect()) return;
    const observer = new MutationObserver(() => {
        if (protect()) observer.disconnect();
    });
    observer.observe(document, {subtree: true, childList: true});
})();
