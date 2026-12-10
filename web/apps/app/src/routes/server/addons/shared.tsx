// Pieces the add-on screens share: the icon (with a fallback), numbers and names in
// short form, and a category chip.
import { Puzzle } from "lucide-react";
import { useState } from "react";
import { cn } from "@/lib/cn";
import type { AddonKind } from "@/lib/types";

export const PLURAL: Record<AddonKind, string> = {
  plugin: "Plugins",
  mod: "Mods",
  datapack: "Datapacks",
};

export const SINGULAR: Record<AddonKind, string> = {
  plugin: "plugin",
  mod: "mod",
  datapack: "datapack",
};

/** 4200000 → "4.2M". */
export function compact(n: number): string {
  return Intl.NumberFormat(undefined, { notation: "compact", maximumFractionDigits: 1 }).format(n);
}

/** "world-generation" → "World generation". */
export function categoryName(name: string): string {
  const words = name.replace(/[-_]/g, " ");
  return words.charAt(0).toUpperCase() + words.slice(1);
}

/** "2 days ago", "3 months ago", from an ISO time. */
export function since(iso: string, now = Date.now()): string {
  const days = Math.floor((now - new Date(iso).getTime()) / 86_400_000);
  if (days < 1) return "today";
  if (days === 1) return "yesterday";
  if (days < 30) return `${days} days ago`;
  const months = Math.round(days / 30.4);
  if (months < 12) return `${months} month${months === 1 ? "" : "s"} ago`;
  const years = Math.round(days / 365);
  return `${years} year${years === 1 ? "" : "s"} ago`;
}

/** The add-on's icon, or a puzzle piece tinted by its colour when it has none (or it fails). */
export function AddonIcon({
  url,
  color,
  size = 40,
  className,
}: {
  url: string | null | undefined;
  color?: number | null;
  size?: number;
  className?: string;
}) {
  const [broken, setBroken] = useState(false);
  const style = { width: size, height: size };
  if (url && !broken)
    return (
      <img
        src={url}
        alt=""
        width={size}
        height={size}
        loading="lazy"
        referrerPolicy="no-referrer"
        onError={() => setBroken(true)}
        className={cn("shrink-0 rounded-[22%] bg-muted object-cover", className)}
        style={style}
      />
    );
  return (
    <span
      aria-hidden="true"
      className={cn(
        "grid shrink-0 place-items-center rounded-[22%] bg-muted text-muted-foreground",
        className,
      )}
      style={{
        ...style,
        ...(color != null
          ? {
              background: `#${color.toString(16).padStart(6, "0")}26`,
              color: `#${color.toString(16).padStart(6, "0")}`,
            }
          : {}),
      }}
    >
      <Puzzle style={{ width: size * 0.45, height: size * 0.45 }} />
    </span>
  );
}

export function CategoryChip({
  name,
  active,
  onClick,
  className,
}: {
  name: string;
  active?: boolean;
  onClick?: () => void;
  className?: string;
}) {
  const classes = cn(
    "inline-flex h-6 items-center rounded-full border px-2.5 text-xs whitespace-nowrap",
    active ? "border-brand/60 bg-brand-wash text-brand" : "text-muted-foreground",
    onClick && !active && "hover:border-foreground/30 hover:text-foreground",
    className,
  );
  if (!onClick) return <span className={classes}>{categoryName(name)}</span>;
  return (
    <button type="button" aria-pressed={active} onClick={onClick} className={classes}>
      {categoryName(name)}
    </button>
  );
}

/** What an install toast says: the add-on by name, any it needed, and when it loads. */
export function installedWords(title: string | undefined, files: string[]): string {
  const extra = files.length - 1;
  const name = title ?? files[0] ?? "It";
  if (extra <= 0) return `${name} installed. It loads at the next start.`;
  return `${name} installed, and ${extra === 1 ? "1 add-on" : `${extra} add-ons`} it needs. They load at the next start.`;
}
