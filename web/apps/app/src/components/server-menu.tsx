// The sidebar's right-click menus: one for a server (power, its tabs, its folder, its
// group, rename, delete) and one for a group (start or stop them all, rename, ungroup).
import { useQuery } from "@tanstack/react-query";
import { useParams } from "@tanstack/react-router";
import {
  Archive,
  Check,
  FileArchive,
  Folder,
  FolderInput,
  FolderMinus,
  FolderPlus,
  MoreHorizontal,
  OctagonX,
  Pencil,
  Play,
  RotateCw,
  Square,
  SquareTerminal,
  Terminal,
  Trash2,
  Ungroup,
} from "lucide-react";
import type { ReactNode } from "react";
import { useConfirm } from "@/components/confirm";
import { openExport } from "@/components/export-server";
import { useAskIfPlaying } from "@/components/power";
import { ContextMenu, ContextMenuContent, ContextMenuTrigger } from "@/components/ui/context-menu";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { toast } from "@/components/ui/toast";
import { reasonPrompt, usePower } from "@/lib/actions";
import { useMayGuarded, useNeedsReason, usePerm } from "@/lib/caller";
import { message } from "@/lib/errors";
import { canStart, isUp } from "@/lib/format";
import { useNavigate } from "@/lib/link";
import { type Machine, useCan, useMachine } from "@/lib/machine";
import type { ServerSummary } from "@/lib/types";

const refreshServers = ({ queryClient }: Machine, id?: string) => {
  void queryClient.invalidateQueries({ queryKey: ["servers"] });
  if (id) void queryClient.invalidateQueries({ queryKey: ["server", id] });
};

/** Moves a server into a group ("" takes it out). */
async function setGroup(machine: Machine, id: string, group: string): Promise<void> {
  await machine.raptr.call("server_settings_set", { id, group });
  refreshServers(machine, id);
}

const canDelete = (s: ServerSummary) =>
  s.state === "stopped" || s.state === "crashed" || s.state === "install_failed";

/** A server's menu on right-click. */
export function ServerContextMenu({
  server,
  groups,
  children,
}: {
  server: ServerSummary;
  groups: string[];
  children: ReactNode;
}) {
  return (
    <ContextMenu>
      <ContextMenuTrigger className="block">{children}</ContextMenuTrigger>
      <ContextMenuContent className="min-w-56">
        <ServerMenuItems server={server} groups={groups} />
      </ContextMenuContent>
    </ContextMenu>
  );
}

/** The same menu from a "…" button (keyboards reach it here). */
export function ServerMoreButton({
  server,
  groups,
  className,
}: {
  server: ServerSummary;
  groups: string[];
  className?: string;
}) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger aria-label={`More for ${server.name}`} className={className}>
        <MoreHorizontal className="size-3.5" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" side="right" className="min-w-56">
        <ServerMenuItems server={server} groups={groups} />
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function ServerMenuItems({ server, groups }: { server: ServerSummary; groups: string[] }) {
  const machine = useMachine();
  const { raptr, q } = machine;
  const can = useCan();
  const navigate = useNavigate();
  const params = useParams({ strict: false }) as { id?: string };
  const power = usePower(server.id);
  const ask = useAskIfPlaying(server.players?.online);
  const { confirm, prompt } = useConfirm();
  const may = usePerm();
  const mayGuarded = useMayGuarded()(server);
  const mayPower = may("power", server.id);
  const maySettings = may("settings", server.id);
  const mayDelete = may("delete", server.id) && mayGuarded;
  const fileManager =
    useQuery({ ...q.tools(), enabled: can("tools_list") }).data?.file_manager ?? "the file manager";
  const id = server.id;
  const up = isUp(server.state);
  const busy = server.state === "starting" || server.state === "stopping";
  const goTo = (tab: string) => void navigate({ to: "/servers/$id/$tab", params: { id, tab } });

  const open = async (w: "editor" | "terminal" | "reveal") => {
    try {
      const r = await raptr.call("open_path", { id, path: "", with: w });
      toast.success(`Opened in ${r.opened}`);
    } catch (e) {
      toast.error("Couldn't open it", message(e));
    }
  };

  const move = async (group: string) => {
    try {
      await setGroup(machine, id, group);
    } catch (e) {
      toast.error("Couldn't move it", message(e));
    }
  };

  const newGroup = async () => {
    const name = await prompt({
      title: "New group",
      description: `${server.name} goes in it. Right-click a server to move it into a group.`,
      label: "Group name",
      confirm: "Make group",
      maxLength: 40,
    });
    if (name?.trim()) await move(name.trim());
  };

  const rename = async () => {
    const name = await prompt({
      title: "Rename server",
      label: "Name",
      initial: server.name,
      confirm: "Rename",
      maxLength: 60,
    });
    if (!name?.trim() || name.trim() === server.name) return;
    try {
      await raptr.call("server_settings_set", { id, name: name.trim() });
      refreshServers(machine, id);
    } catch (e) {
      toast.error("Couldn't rename it", message(e));
    }
  };

  const remove = async () => {
    const ok = await confirm({
      title: `Delete ${server.name}?`,
      description:
        "The server's folder, worlds included, is deleted. Its backups stay in Raptr's backups folder.",
      confirm: "Delete it",
      destructive: true,
      typeToConfirm: server.name,
    });
    if (!ok) return;
    try {
      await raptr.call("delete_server", { id, confirm: true });
      toast.success(`Deleted ${server.name}`);
      if (params.id === id) void navigate({ to: "/" });
      refreshServers(machine);
    } catch (e) {
      toast.error("Couldn't delete it", message(e));
    }
  };

  return (
    <>
      {mayPower && canStart(server.state) && (
        <DropdownMenuItem onClick={() => power.mutate("start")}>
          <Play /> Start
        </DropdownMenuItem>
      )}
      {mayPower && up && !busy && (
        <>
          <DropdownMenuItem
            onClick={() => void ask("stop").then((ok) => ok && power.mutate("stop"))}
          >
            <Square /> Stop
          </DropdownMenuItem>
          <DropdownMenuItem
            onClick={() => void ask("restart").then((ok) => ok && power.mutate("restart"))}
          >
            <RotateCw /> Restart
          </DropdownMenuItem>
        </>
      )}
      {busy && may("kill", server.id) && mayGuarded && (
        <DropdownMenuItem variant="destructive" onClick={() => power.mutate("kill")}>
          <OctagonX /> Force stop
        </DropdownMenuItem>
      )}
      <DropdownMenuSeparator />
      <DropdownMenuItem onClick={() => goTo("console")}>
        <Terminal /> Console
      </DropdownMenuItem>
      {may("files.read", server.id) && (
        <DropdownMenuItem onClick={() => goTo("files")}>
          <Folder /> Files
        </DropdownMenuItem>
      )}
      {may("backups", server.id) && (
        <DropdownMenuItem onClick={() => goTo("backups")}>
          <Archive /> Backups
        </DropdownMenuItem>
      )}
      {can("open_path") && (
        <>
          <DropdownMenuSeparator />
          <DropdownMenuItem onClick={() => void open("reveal")}>
            <Folder /> Show in {fileManager}
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => void open("editor")}>
            <Pencil /> Open in your editor
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => void open("terminal")}>
            <SquareTerminal /> Open a terminal here
          </DropdownMenuItem>
        </>
      )}
      {maySettings && <DropdownMenuSeparator />}
      {maySettings && (
        <DropdownMenuSub>
          <DropdownMenuSubTrigger>
            <FolderInput /> Move to group
          </DropdownMenuSubTrigger>
          <DropdownMenuSubContent className="min-w-44">
            {groups.map((g) => (
              <DropdownMenuItem key={g} onClick={() => void move(g)} disabled={server.group === g}>
                {server.group === g ? <Check /> : <span className="size-4" />}
                <span className="truncate">{g}</span>
              </DropdownMenuItem>
            ))}
            {groups.length > 0 && <DropdownMenuSeparator />}
            <DropdownMenuItem onClick={() => void newGroup()}>
              <FolderPlus /> New group…
            </DropdownMenuItem>
            {server.group && (
              <DropdownMenuItem onClick={() => void move("")}>
                <FolderMinus /> Remove from group
              </DropdownMenuItem>
            )}
          </DropdownMenuSubContent>
        </DropdownMenuSub>
      )}
      {maySettings && (
        <DropdownMenuItem onClick={() => void rename()}>
          <Pencil /> Rename…
        </DropdownMenuItem>
      )}
      {can("server_export", id) && (
        <DropdownMenuItem onClick={() => openExport(machine, server)}>
          <FileArchive /> Export server…
        </DropdownMenuItem>
      )}
      {mayDelete && (
        <>
          <DropdownMenuSeparator />
          <DropdownMenuItem
            variant="destructive"
            disabled={!canDelete(server)}
            onClick={() => void remove()}
          >
            <Trash2 /> {canDelete(server) ? "Delete…" : "Delete (stop it first)"}
          </DropdownMenuItem>
        </>
      )}
    </>
  );
}

export function GroupContextMenu({
  group,
  servers,
  collapsed,
  children,
}: {
  group: string;
  servers: ServerSummary[];
  collapsed: string[];
  children: ReactNode;
}) {
  const machine = useMachine();
  const { raptr, q, queryClient } = machine;
  const { confirm, prompt } = useConfirm();
  const may = usePerm();
  const needsReason = useNeedsReason();
  const mayPower = servers.some((s) => may("power", s.id));
  const maySettings = servers.every((s) => may("settings", s.id));
  const startable = servers.filter((s) => canStart(s.state) && may("power", s.id));
  const canStop = servers.filter((s) => s.state === "running" && may("power", s.id));

  const all = async (action: "start" | "stop", list: ServerSummary[]) => {
    const failed: string[] = [];
    // Protected ones through Raptr Cloud: one reason for them all.
    let reason: string | undefined;
    if (list.some((s) => needsReason(s))) {
      reason = (await prompt(reasonPrompt(action, group))) ?? undefined;
      if (!reason) return;
    }
    await Promise.all(
      list.map((s) =>
        raptr
          .call(action, { id: s.id, ...(reason ? { reason } : {}) })
          .catch(() => failed.push(s.name)),
      ),
    );
    refreshServers(machine);
    if (failed.length) toast.error(`Couldn't ${action} ${failed.join(", ")}`);
  };

  const rename = async () => {
    const name = (
      await prompt({
        title: "Rename group",
        label: "Group name",
        initial: group,
        confirm: "Rename",
        maxLength: 40,
      })
    )?.trim();
    if (!name || name === group) return;
    try {
      for (const s of servers) await raptr.call("server_settings_set", { id: s.id, group: name });
      if (collapsed.includes(group)) {
        const r = await raptr.call("settings_set", {
          collapsed_groups: collapsed.map((g) => (g === group ? name : g)),
        });
        queryClient.setQueryData(q.settings().queryKey, r);
      }
    } catch (e) {
      toast.error("Couldn't rename the group", message(e));
    }
    refreshServers(machine);
  };

  const ungroup = async () => {
    const ok = await confirm({
      title: `Ungroup ${group}?`,
      description: "Its servers stay; they just aren't grouped any more.",
      confirm: "Ungroup",
    });
    if (!ok) return;
    try {
      for (const s of servers) await raptr.call("server_settings_set", { id: s.id, group: "" });
    } catch (e) {
      toast.error("Couldn't ungroup it", message(e));
    }
    refreshServers(machine);
  };

  return (
    <ContextMenu>
      <ContextMenuTrigger className="block">{children}</ContextMenuTrigger>
      <ContextMenuContent className="min-w-52">
        {mayPower && (
          <>
            <DropdownMenuItem
              disabled={!startable.length}
              onClick={() => void all("start", startable)}
            >
              <Play /> Start all
            </DropdownMenuItem>
            <DropdownMenuItem disabled={!canStop.length} onClick={() => void all("stop", canStop)}>
              <Square /> Stop all
            </DropdownMenuItem>
          </>
        )}
        {mayPower && maySettings && <DropdownMenuSeparator />}
        {maySettings && (
          <>
            <DropdownMenuItem onClick={() => void rename()}>
              <Pencil /> Rename group…
            </DropdownMenuItem>
            <DropdownMenuItem onClick={() => void ungroup()}>
              <Ungroup /> Ungroup
            </DropdownMenuItem>
          </>
        )}
      </ContextMenuContent>
    </ContextMenu>
  );
}
