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
import { useCan, useMachine } from "@/lib/machine";
import { openWith } from "@/lib/open";
import { askAi } from "./diagnosis";

/** Open the server's folder with the tools on this computer. */
export function OpenMenu({ id }: { id: string }) {
  const machine = useMachine();
  const { q } = machine;
  const can = useCan();
  const tools = useQuery({ ...q.tools(), enabled: can("open_path") }).data;
  const fileManager = tools?.file_manager ?? "the file manager";
  // Everything here opens something on this computer.
  if (!can("open_path") && !can("ask_ai")) return null;
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={<Button variant="outline" size="icon" aria-label="Open the server's folder" />}
      >
        <MoreHorizontal />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="min-w-56">
        {can("open_path") && (
          <>
            <DropdownMenuItem onClick={() => void openWith(machine, id, "", "editor")}>
              <Pencil /> Open in your editor
            </DropdownMenuItem>
            <DropdownMenuItem onClick={() => void openWith(machine, id, "", "terminal")}>
              <SquareTerminal /> Open a terminal here
            </DropdownMenuItem>
            <DropdownMenuItem onClick={() => void openWith(machine, id, "", "reveal")}>
              <Folder /> Show in {fileManager}
            </DropdownMenuItem>
            <DropdownMenuSeparator />
          </>
        )}
        {can("ask_ai") && (
          <DropdownMenuItem onClick={() => void askAi(machine, id)}>
            <Sparkles /> Ask AI about this server
          </DropdownMenuItem>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
