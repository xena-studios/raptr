import { Link, useParams } from "@tanstack/react-router";

export const SECTIONS = [
  { id: "general", label: "General" },
  { id: "appearance", label: "Appearance" },
  { id: "about", label: "About" },
] as const;

export function Settings() {
  const { section } = useParams({ from: "/settings/$section" });
  return (
    <div className="flex h-full">
      <nav aria-label="Settings" className="w-48 shrink-0 border-r p-3 pt-8">
        {SECTIONS.map((s) => (
          <Link
            key={s.id}
            to="/settings/$section"
            params={{ section: s.id }}
            className="block rounded-md px-2 py-1.5 text-sm text-muted-foreground hover:bg-muted hover:text-foreground"
            activeProps={{ className: "bg-muted text-foreground" }}
          >
            {s.label}
          </Link>
        ))}
      </nav>
      <div className="min-w-0 flex-1 overflow-y-auto p-8">{section}</div>
    </div>
  );
}
