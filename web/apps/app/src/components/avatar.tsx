// A person's picture, or their initials on a colour taken from who they are (the same
// colour everywhere they appear). Pictures come from Raptr Cloud (`/v1/avatars/…`), never
// from GitHub, Google or Discord directly.
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { cloudQ } from "@/lib/cloud";
import { cn } from "@/lib/cn";
import { queryClient } from "@/lib/queries";

const SIZES = {
  xs: "size-5 text-[0.55rem]",
  sm: "size-7 text-[0.65rem]",
  md: "size-9 text-xs",
  lg: "size-16 text-lg",
} as const;

/** Up to two letters: the first of the first and last words ("Ada Lovelace" → "AL"). */
export function initials(name: string): string {
  const words = name
    .trim()
    .replace(/[@.].*$/, "")
    .split(/[\s_-]+/)
    .filter(Boolean);
  const first = [...(words[0] ?? "?")][0] ?? "?";
  const last = words.length > 1 ? ([...(words[words.length - 1] ?? "")][0] ?? "") : "";
  return (first + last).toUpperCase();
}

/** A hue from an id: stable, and spread around the wheel. */
export function hueOf(id: string): number {
  let h = 2166136261;
  for (let i = 0; i < id.length; i++) h = Math.imul(h ^ id.charCodeAt(i), 16777619);
  return (h >>> 0) % 360;
}

/** Where a picture loads from: Cloud's own paths are under the Cloud URL (the same origin
 *  in the web app; the desktop app's web view needs the full address). */
export function useAvatarSrc(url: string | null | undefined): string | null {
  const base = useQuery(
    { ...cloudQ.url(), enabled: Boolean(url?.startsWith("/")) },
    queryClient,
  ).data;
  if (!url) return null;
  if (!url.startsWith("/")) return url;
  if (typeof location !== "undefined" && base && new URL(base).origin === location.origin)
    return url;
  return base ? new URL(url, base).toString() : null;
}

export function Avatar({
  id,
  name,
  url,
  size = "md",
  className,
}: {
  /** Who it is (a user id), for the initials' colour. */
  id: string;
  name: string;
  url?: string | null;
  size?: keyof typeof SIZES;
  className?: string;
}) {
  const src = useAvatarSrc(url);
  const [failed, setFailed] = useState<string | null>(null);
  const showImage = src && failed !== src;
  return (
    <span
      aria-hidden="true"
      style={{ "--avatar-hue": hueOf(id) } as React.CSSProperties}
      className={cn(
        "avatar relative inline-grid shrink-0 place-items-center overflow-hidden rounded-full font-semibold select-none",
        SIZES[size],
        !showImage && "avatar-initials",
        className,
      )}
    >
      {showImage ? (
        <img
          src={src}
          alt=""
          className="size-full object-cover"
          loading="lazy"
          decoding="async"
          referrerPolicy="no-referrer"
          onError={() => setFailed(src)}
        />
      ) : (
        initials(name)
      )}
    </span>
  );
}
