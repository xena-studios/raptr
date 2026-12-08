// The look: light or dark (or the system's), the style (standard, high contrast, calm)
// and the text size, from the app's settings. Applied to <html> so the tokens and
// `dark:` follow.
import { useEffect } from "react";
import { inDesktop } from "@/lib/raptr";

export type ThemeChoice = "system" | "light" | "dark";
export type ThemeStyle = "standard" | "high-contrast" | "calm";

const media =
  typeof window !== "undefined" ? window.matchMedia("(prefers-color-scheme: dark)") : null;

export function applyTheme(choice: ThemeChoice, style: ThemeStyle, textSize: number): void {
  const root = document.documentElement;
  const dark = choice === "dark" || (choice === "system" && (media?.matches ?? true));
  root.dataset.theme = dark ? "dark" : "light";
  root.dataset.style = style;
  root.style.fontSize = `${Math.min(24, Math.max(12, textSize || 16))}px`;
  try {
    localStorage.setItem("raptr.theme", JSON.stringify({ choice, style, textSize }));
  } catch {
    // Private storage off: the theme still applies, it just isn't remembered early.
  }
  windowTheme(choice);
}

let lastWindowTheme: ThemeChoice | undefined;
/** The window's own look follows too (on macOS: the window buttons, menus, dialogs and
 *  the About panel), or the system's when it's "system". */
function windowTheme(choice: ThemeChoice): void {
  if (!inDesktop || choice === lastWindowTheme) return;
  lastWindowTheme = choice;
  void import("@tauri-apps/api/window")
    .then(({ getCurrentWindow }) =>
      getCurrentWindow().setTheme(choice === "system" ? null : choice),
    )
    .catch(() => {});
}

/** Before React draws anything: the last theme, so the window doesn't flash. */
export function applySavedTheme(): void {
  let saved = { choice: "system" as ThemeChoice, style: "standard" as ThemeStyle, textSize: 16 };
  try {
    saved = { ...saved, ...JSON.parse(localStorage.getItem("raptr.theme") ?? "{}") };
  } catch {
    // Nothing saved yet.
  }
  applyTheme(saved.choice, saved.style, saved.textSize);
}

/** Keeps the theme in step with the settings, and with the system when it's "system". */
export function useTheme(choice: ThemeChoice, style: ThemeStyle, textSize: number): void {
  useEffect(() => {
    applyTheme(choice, style, textSize);
    if (choice !== "system" || !media) return;
    const onChange = () => applyTheme(choice, style, textSize);
    media.addEventListener("change", onChange);
    return () => media.removeEventListener("change", onChange);
  }, [choice, style, textSize]);
}
