import { Link } from "@tanstack/react-router";
import { ArrowRight, FolderInput } from "lucide-react";
import { Logo } from "@/components/logo";
import { buttonVariants } from "@/components/ui/button";

/** No servers yet: what Raptr does, and the first step. */
export function Welcome() {
  return (
    <div
      data-tauri-drag-region="deep"
      className="grid h-full place-items-center overflow-y-auto p-8"
    >
      <div className="max-w-lg text-center">
        <Logo className="mx-auto size-14 text-brand" />
        <p className="mt-6 font-mono text-[0.6875rem] tracking-[0.08em] text-brand">RAPTR</p>
        <h1 className="mt-2 text-3xl font-semibold tracking-tight text-balance">
          Game servers on your own computer
        </h1>
        <p className="mt-3 text-muted-foreground text-pretty">
          Pick a game, give it a name, and Raptr downloads it, sets it up and keeps it running.
          Minecraft, Valheim, Terraria, Palworld and more, or any Pterodactyl egg.
        </p>
        <div className="mt-8 flex flex-wrap justify-center gap-2">
          <Link to="/new" className={buttonVariants({ size: "lg" })}>
            Make your first server <ArrowRight data-icon="inline-end" />
          </Link>
          <Link
            to="/new"
            search={{ mode: "import" }}
            className={buttonVariants({ size: "lg", variant: "outline" })}
          >
            <FolderInput data-icon="inline-start" /> Bring one you have
          </Link>
        </div>
      </div>
    </div>
  );
}
