import { loadReleases } from "../lib/releases.mjs";

// The CDN answers for five minutes and refreshes in the background after that,
// so visitors never wait for GitHub and its rate limit stays far away.
export async function GET() {
  try {
    const releases = await loadReleases({ token: process.env.GITHUB_TOKEN });
    return Response.json(releases, {
      headers: {
        "cache-control": "public, max-age=60",
        "vercel-cdn-cache-control": "public, max-age=300, stale-while-revalidate=86400, stale-if-error=604800",
      },
    });
  } catch (error) {
    console.error(error);
    return Response.json({ error: "unavailable" }, { status: 502, headers: { "cache-control": "no-store" } });
  }
}
