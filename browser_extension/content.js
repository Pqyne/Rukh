(function () {
  if (document.getElementById("rukh-open-btn")) return;

  function isGamePage(url) {
    try {
      const u = new URL(url);
      if (u.hostname.endsWith("lichess.org")) {
        const segs = u.pathname.split("/").filter(Boolean);
        return segs.length >= 1 && /^[a-zA-Z0-9]{8,12}$/.test(segs[0]);
      }
      if (u.hostname.endsWith("chess.com")) {
        return /\/game\/(live|daily)\/\d+/.test(u.pathname) || /\/analysis\/game\/(live|daily)\/\d+/.test(u.pathname);
      }
    } catch (_) {}
    return false;
  }

  function ensureButton() {
    const existing = document.getElementById("rukh-open-btn");
    if (!isGamePage(location.href)) {
      if (existing) existing.remove();
      return;
    }
    if (existing) return;

    const btn = document.createElement("button");
    btn.id = "rukh-open-btn";
    btn.type = "button";
    btn.textContent = "Open in Rukh";
    btn.style.cssText = [
      "position:fixed",
      "right:18px",
      "bottom:18px",
      "z-index:2147483647",
      "padding:10px 16px",
      "border:none",
      "border-radius:8px",
      "background:#4e8a3d",
      "color:#ffffff",
      "font:600 13px/1 system-ui,-apple-system,sans-serif",
      "box-shadow:0 4px 14px rgba(0,0,0,0.35)",
      "cursor:pointer"
    ].join(";");
    btn.addEventListener("mouseenter", () => { btn.style.background = "#5da04a"; });
    btn.addEventListener("mouseleave", () => { btn.style.background = "#4e8a3d"; });
    btn.addEventListener("click", () => {
      const deepLink = "rukh://import?url=" + encodeURIComponent(location.href);
      window.location.href = deepLink;
    });
    document.body.appendChild(btn);
  }

  ensureButton();
  let lastUrl = location.href;
  setInterval(() => {
    if (location.href !== lastUrl) {
      lastUrl = location.href;
      ensureButton();
    }
  }, 1000);
})();
