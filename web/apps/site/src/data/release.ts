// What the download page and /install.sh expect from a GitHub release.
//
// The release workflow must attach assets with exactly these names, so that
// https://github.com/xena-studios/raptr/releases/latest/download/<name> always
// points at the newest build. Keep this list, public/install.sh and the
// release workflow in step.

export const REPO = "xena-studios/raptr";
export const REPO_URL = `https://github.com/${REPO}`;
export const RELEASES_URL = `${REPO_URL}/releases`;
export const latestAsset = (name: string) => `${RELEASES_URL}/latest/download/${name}`;

export type OsId = "mac" | "windows" | "linux";

export interface Download {
  os: OsId;
  label: string;
  detail: string;
  file: string;
}

/** The desktop app, per OS and chip. */
export const DOWNLOADS: Download[] = [
  { os: "mac", label: "Apple Silicon", detail: "M1 and later · macOS 12.3+", file: "raptr-macos-arm64.dmg" },
  { os: "mac", label: "Intel", detail: "macOS 12.3+", file: "raptr-macos-x64.dmg" },
  { os: "windows", label: "Windows installer", detail: "Windows 10 and 11 · x64", file: "raptr-windows-x64-setup.exe" },
  { os: "linux", label: "Debian / Ubuntu (.deb)", detail: "x64", file: "raptr-linux-x64.deb" },
  { os: "linux", label: "AppImage", detail: "Any distro · x64", file: "raptr-linux-x64.AppImage" },
];

/** The `raptr` command on its own (for servers), as fetched by /install.sh. */
export const CLI_ASSETS = [
  "raptr-cli-linux-x64.tar.gz",
  "raptr-cli-linux-arm64.tar.gz",
  "raptr-cli-macos-arm64.tar.gz",
  "raptr-cli-macos-x64.tar.gz",
];

/** `sha256sum` output for every asset above. */
export const CHECKSUMS = "SHA256SUMS";

export const OS_NAMES: Record<OsId, string> = { mac: "macOS", windows: "Windows", linux: "Linux" };

/** Raptr Cloud: the web app and its API, on one origin. */
export const CLOUD_URL = "https://cloud.raptr.dev";

export const INSTALL_COMMAND = "curl -fsSL https://raptr.dev/install.sh | sh";

export interface Release {
  version: string;
  date: string;
  url: string;
}

let cached: Promise<Release | null> | undefined;

/**
 * The newest published release, looked up once per build. Null (the "coming
 * soon" state) until a release with the desktop downloads exists, while the repo
 * is private, or when GitHub can't be reached. GITHUB_TOKEN, when set, avoids the
 * API's rate limit in CI.
 *
 * RAPTR_RELEASE=none skips the lookup. RAPTR_RELEASE=required fails the build
 * instead of falling back to "coming soon": the site deploy sets it when a release
 * is published, so a failed lookup can't ship a download page without downloads.
 */
export function latestRelease(): Promise<Release | null> {
  cached ??= lookup();
  return cached;
}

async function lookup(): Promise<Release | null> {
  const mode = process.env.RAPTR_RELEASE;
  if (mode === "none") return null;
  const found = await find();
  if (typeof found === "string") {
    if (mode === "required") {
      throw new Error(`RAPTR_RELEASE=required, but there's no release to show: ${found}`);
    }
    return null;
  }
  return found;
}

/** The release, or why there's none. */
async function find(): Promise<Release | string> {
  try {
    const headers: Record<string, string> = { accept: "application/vnd.github+json" };
    if (process.env.GITHUB_TOKEN) headers.authorization = `Bearer ${process.env.GITHUB_TOKEN}`;
    const res = await fetch(`https://api.github.com/repos/${REPO}/releases/latest`, {
      headers,
      signal: AbortSignal.timeout(process.env.RAPTR_RELEASE === "required" ? 30_000 : 5000),
    });
    if (!res.ok) return `GitHub answered ${res.status} ${res.statusText}`;
    const json = (await res.json()) as {
      tag_name: string;
      published_at: string;
      html_url: string;
      assets: { name: string }[];
    };
    const names = new Set(json.assets.map((a) => a.name));
    const missing = DOWNLOADS.filter((d) => !names.has(d.file)).map((d) => d.file);
    if (missing.length) return `${json.tag_name} has no ${missing.join(", ")}`;
    return { version: json.tag_name.replace(/^v/, ""), date: json.published_at.slice(0, 10), url: json.html_url };
  } catch (e) {
    return `couldn't reach GitHub (${e instanceof Error ? e.message : String(e)})`;
  }
}
