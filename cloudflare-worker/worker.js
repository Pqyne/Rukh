// Cloudflare Worker proxy for Rukh in-app feedback -> GitHub Issues.
// Deploy on Cloudflare Workers and set these secrets in Worker Settings:
//   GITHUB_TOKEN  = fine-grained PAT with `issues: write` on Pqyne/Rukh
//   GITHUB_REPO   = "Pqyne/Rukh" (optional, defaults to Pqyne/Rukh)

export default {
  async fetch(request, env) {
    if (request.method === "OPTIONS") {
      return new Response(null, { status: 204, headers: corsHeaders() });
    }
    if (request.method !== "POST") {
      return json({ error: "Method not allowed" }, 405);
    }

    let body;
    try {
      body = await request.json();
    } catch {
      return json({ error: "Invalid JSON" }, 400);
    }

    const message = String(body.message || "").trim();
    const version = String(body.version || "unknown").trim();
    if (!message || message.length < 3) {
      return json({ error: "Message is too short" }, 400);
    }
    if (message.length > 4000) {
      return json({ error: "Message is too long" }, 400);
    }

    const repo = env.GITHUB_REPO || "Pqyne/Rukh";
    const token = env.GITHUB_TOKEN;
    if (!token) {
      return json({ error: "Server not configured" }, 500);
    }

    const title = `[Feedback] ${message.slice(0, 60).replace(/\s+/g, " ")}`;
    const issueBody = `${message}\n\n---\n_Sent from Rukh ${version}_`;

    const gh = await fetch(`https://api.github.com/repos/${repo}/issues`, {
      method: "POST",
      headers: {
        Authorization: `Bearer ${token}`,
        Accept: "application/vnd.github+json",
        "User-Agent": "rukh-feedback-worker",
        "Content-Type": "application/json",
      },
      body: JSON.stringify({
        title,
        body: issueBody,
        labels: ["feedback"],
      }),
    });

    if (!gh.ok) {
      const errText = await gh.text();
      return json({ error: "GitHub API error", detail: errText.slice(0, 200) }, 502);
    }

    return json({ ok: true }, 200);
  },
};

function corsHeaders() {
  return {
    "Access-Control-Allow-Origin": "*",
    "Access-Control-Allow-Methods": "POST, OPTIONS",
    "Access-Control-Allow-Headers": "Content-Type",
  };
}

function json(data, status) {
  return new Response(JSON.stringify(data), {
    status,
    headers: { "Content-Type": "application/json", ...corsHeaders() },
  });
}
