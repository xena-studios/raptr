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
  // Section addresses with no page of their own go to the section's first page.
  redirects: {
    "/docs/getting-started": "/docs/getting-started/install/",
    "/docs/running": "/docs/running/console/",
    // The developer page's words are now the home page's.
    "/for/developers": "/",
  },
  vite: {
    plugins: [tailwindcss()],
    // Fonts are files, not data: URLs, since the CSP's font-src is 'self'.
    build: { assetsInlineLimit: 0 },
  },
  integrations: [
    starlight({
      title: "Raptr Docs",
      description:
        "How to install Raptr, run game servers on your own computer, share them online, and drive them from AI tools.",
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
      // The footer ends with the legal links and the Xena row, as on every other page.
      components: {
        SocialIcons: "./src/components/docs/SocialIcons.astro",
        ThemeProvider: "./src/components/docs/ThemeProvider.astro",
        Footer: "./src/components/docs/Footer.astro",
      },
      head: [
        { tag: "link", attrs: { rel: "icon", href: "/favicon.ico", sizes: "32x32" } },
        { tag: "meta", attrs: { property: "og:image", content: "https://raptr.dev/og.png" } },
        { tag: "meta", attrs: { name: "twitter:card", content: "summary_large_image" } },
        // Keyboard access: a code block or table that scrolls sideways takes focus (so arrow keys
        // scroll it), and the search button's name includes the shortcut it shows.
        {
          tag: "script",
          content:
            'addEventListener("DOMContentLoaded",()=>{const f=()=>{for(const p of document.querySelectorAll(".expressive-code pre,.sl-markdown-content table"))p.scrollWidth>p.clientWidth?p.setAttribute("tabindex","0"):p.removeAttribute("tabindex")};f();addEventListener("resize",f);const b=document.querySelector("button[data-open-modal]"),k=b&&b.querySelector(":scope>kbd");if(k&&getComputedStyle(k).display!=="none")b.setAttribute("aria-label","Search "+[...k.querySelectorAll("kbd")].map(x=>x.textContent).join(" "))})',
        },
      ],
      // Commands look like the terminal they're pasted into, in both themes.
      expressiveCode: {
        themes: ["github-dark-default"],
        styleOverrides: {
          // The site's terminal: soft corners, a dark hairline, in both themes.
          borderRadius: "12px",
          borderColor: "#1f2127",
          codeBackground: "#0a0c11",
          uiFontFamily: "var(--raptr-font-sans)",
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
      plugins: [starlightLinksValidator({ exclude: ["/", "/download", "/download/", "/pricing", "/blog", "/blog/**", "/cloud", "/cloud/", "/features", "/legal", "/legal/", "/legal/privacy", "/legal/privacy/", "/legal/terms", "/legal/terms/", "/install.sh", "/docs/uninstall/"] })],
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
            "docs/running/game-mods",
            "docs/running/backups",
            "docs/running/databases",
            "docs/running/schedules",
            "docs/running/crashes",
            "docs/running/updates",
            "docs/running/power",
            "docs/running/move",
          ],
        },
        { label: "Sharing online", items: ["docs/sharing-online", "docs/custom-domains"] },
        {
          label: "Other machines",
          items: [
            "docs/other-machines",
            "docs/raptr-cloud",
            "docs/teams",
            "docs/self-hosting-cloud",
            "docs/cloud-troubleshooting",
          ],
        },
        { label: "AI tools", items: ["docs/ai-tools"] },
        { label: "Command line", items: ["docs/cli", "docs/headless"] },
        {
          label: "Help",
          items: [
            "docs/troubleshooting",
            "docs/data-folder",
            "docs/updates",
            "docs/uninstall",
            "docs/faq",
          ],
        },
      ],
    }),
  ],
});
