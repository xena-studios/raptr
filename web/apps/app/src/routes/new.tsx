import { PageHeader } from "@/components/page";

export function NewServer() {
  return (
    <div className="h-full overflow-y-auto">
      <div data-tauri-drag-region className="h-6" />
      <div className="mx-auto max-w-4xl px-8 pb-10">
        <PageHeader eyebrow="New server" title="Pick a game" />
      </div>
    </div>
  );
}
