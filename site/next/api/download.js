import { loadReleases, PLATFORMS, RELEASES_PAGE } from "../lib/releases.mjs";

const redirect = (location, cache) =>
  new Response(null, { status: 302, headers: { location, "cache-control": "no-store", ...cache } });

/** /download/{windows,portable,mac-arm,mac-intel} -> the newest installer. */
export async function GET(request) {
  const platform = new URL(request.url).searchParams.get("platform");
  if (!PLATFORMS.includes(platform)) return redirect("/#download");
  try {
    const releases = await loadReleases({ token: process.env.GITHUB_TOKEN });
    // A platform can miss one release: give the newest build that exists.
    const file = releases.find((r) => r.files[platform])?.files[platform];
    if (file) {
      return redirect(file.url, {
        "vercel-cdn-cache-control": "public, max-age=300, stale-while-revalidate=86400",
      });
    }
  } catch (error) {
    console.error(error);
  }
  return redirect(`${RELEASES_PAGE}/latest`);
}
