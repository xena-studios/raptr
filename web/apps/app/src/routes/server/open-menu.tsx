import { useQuery } from "@tanstack/react-query";
import { Folder, MoreHorizontal, Pencil, Sparkles, SquareTerminal } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { q } from "@/lib/queries";
import { askAi } from "./diagnosis";
import { openWith } from "./files-tab";

/** Open the server's folder with the tools on this computer. */
export function OpenMenu({ id }: { id: string }) {
  const tools = useQuery(q.tools()).data;
  const fileManager = tools?.file_manager ?? "the file manager";
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={<Button variant="outline" size="icon" aria-label="Open the server's folder" />}
      >
        <MoreHorizontal />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="min-w-56">
        <DropdownMenuItem onClick={() => void openWith(id, "", "editor")}>
          <Pencil /> Open in your editor
        </DropdownMenuItem>
        <DropdownMenuItem onClick={() => void openWith(id, "", "terminal")}>
          <SquareTerminal /> Open a terminal here
        </DropdownMenuItem>
        <DropdownMenuItem onClick={() => void openWith(id, "", "reveal")}>
          <Folder /> Show in {fileManager}
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuItem onClick={() => void askAi(id)}>
          <Sparkles /> Ask AI about this server
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
