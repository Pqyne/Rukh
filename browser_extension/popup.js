const openBtn = document.getElementById("openBtn");
const statusEl = document.getElementById("status");

function supported(url) {
  return (
    typeof url === "string" &&
    (url.includes("lichess.org/") || url.includes("chess.com/"))
  );
}

openBtn.addEventListener("click", () => {
  chrome.tabs.query({ active: true, currentWindow: true }, (tabs) => {
    const tab = tabs && tabs[0];
    const url = tab && tab.url;
    if (!supported(url)) {
      statusEl.textContent = "Open a Lichess or Chess.com game tab first.";
      return;
    }
    const target = "rukh://import?url=" + encodeURIComponent(url);
    chrome.tabs.update(tab.id, { url: target });
    statusEl.textContent = "Sent to Rukh.";
  });
});
