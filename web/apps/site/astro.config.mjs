// raptr.dev: the site (landing, features, download, pricing, blog) and the docs
// at /docs (Starlight), built to static files in dist/ and served by a
// Cloudflare Worker with static assets only (wrangler.jsonc).
import starlight from "@astrojs/starlight";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "astro/config";
import starlightLinksValidator from "starlight-links-validator";

export default defineConfig({
  site: "https://raptr.dev",
  output: "static",
  trailingSlash: "ignore",
  // Hashed build files go in /assets (cached forever by public/_headers).
  build: { assets: "assets" },
  vite: {
    plugins: [tailwindcss()],
    // Fonts are files, not data: URLs, since the CSP's font-src is 'self'.
    build: { assetsInlineLimit: 0 },
  },
  integrations: [
    starlight({
      title: "Raptr Docs",
      description:
        "How to install Raptr, make and run game servers on your own computer, share them online, and drive them from Claude Code, Codex and other AI tools.",
      logo: {
        dark: "./src/assets/brand/logo-dark.svg",
        light: "./src/assets/brand/logo-light.svg",
        replacesTitle: true,
      },
      favicon: "/favicon.svg",
      // Our own 404 page (src/pages/404.astro) covers the whole site.
      disable404Route: true,
      customCss: ["./src/styles/starlight.css"],
      // Download beside GitHub in the docs header, as on every other page.
      components: { SocialIcons: "./src/components/docs/SocialIcons.astro" },
      head: [
        { tag: "meta", attrs: { property: "og:image", content: "https://raptr.dev/og.png" } },
        { tag: "meta", attrs: { name: "twitter:card", content: "summary_large_image" } },
        // Keyboard access: a code block that scrolls sideways takes focus (so arrow keys
        // scroll it), and the search button's name includes the shortcut it shows.
        {
          tag: "script",
          content:
            'addEventListener("DOMContentLoaded",()=>{const f=()=>{for(const p of document.querySelectorAll(".expressive-code pre"))p.scrollWidth>p.clientWidth?p.setAttribute("tabindex","0"):p.removeAttribute("tabindex")};f();addEventListener("resize",f);const b=document.querySelector("button[data-open-modal]"),k=b&&b.querySelector(":scope>kbd");if(k&&getComputedStyle(k).display!=="none")b.setAttribute("aria-label","Search "+[...k.querySelectorAll("kbd")].map(x=>x.textContent).join(" "))})',
        },
      ],
      // Commands look like the terminal they're pasted into, in both themes.
      expressiveCode: {
        themes: ["github-dark-default"],
        styleOverrides: {
          borderRadius: "6px",
          codeBackground: "#0a0c11",
          frames: {
            // Flat, like the rest of the site: tone and a hairline, no drop shadow.
            frameBoxShadowCssValue: "none",
            terminalBackground: "#0a0c11",
            terminalTitlebarBackground: "#0a0c11",
            editorTabBarBackground: "#0a0c11",
          },
        },
      },
      social: [{ icon: "github", label: "Source code", href: "https://github.com/xena-studios/raptr" }],
      editLink: { baseUrl: "https://github.com/xena-studios/raptr/edit/main/web/apps/site/" },
      plugins: [starlightLinksValidator({ exclude: ["/", "/download", "/download/", "/pricing", "/blog", "/blog/**", "/cloud", "/cloud/", "/features", "/legal", "/legal/", "/legal/privacy", "/legal/privacy/", "/legal/terms", "/legal/terms/", "/install.sh"] })],
      sidebar: [
        {
          label: "Getting started",
          items: [
            { label: "Welcome", link: "/docs/" },
            "docs/getting-started/install",
            "docs/getting-started/first-server",
            "docs/getting-started/import",
            "docs/getting-started/join",
          ],
        },
        { label: "The server library", items: ["docs/library", "docs/eggs", "docs/blueprints"] },
        {
          label: "Running a server",
          items: [
            "docs/running/console",
            "docs/running/players",
            "docs/running/files",
            "docs/running/addons",
            "docs/running/backups",
            "docs/running/schedules",
            "docs/running/crashes",
            "docs/running/updates",
            "docs/running/power",
          ],
        },
        { label: "Sharing online", items: ["docs/sharing-online"] },
        { label: "Other machines", items: ["docs/other-machines", "docs/raptr-cloud", "docs/teams"] },
        { label: "AI tools", items: ["docs/ai-tools"] },
        { label: "Command line", items: ["docs/cli", "docs/headless"] },
        { label: "Help", items: ["docs/troubleshooting", "docs/updates", "docs/uninstall", "docs/faq"] },
      ],
    }),
  ],
});
