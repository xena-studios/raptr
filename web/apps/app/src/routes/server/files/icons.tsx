// An icon for each kind of file, coloured by kind.
import {
  File,
  FileArchive,
  FileCode,
  FileImage,
  FileText,
  Folder,
  FolderOpen,
  Package,
} from "lucide-react";
import { cn } from "@/lib/cn";
import { isArchive, isImage } from "./model";

export function FileIcon({
  name,
  dir,
  open,
  className,
}: {
  name: string;
  dir: boolean;
  open?: boolean;
  className?: string;
}) {
  const c = cn("size-4 shrink-0", className);
  if (dir)
    return open ? (
      <FolderOpen className={cn(c, "text-brand")} />
    ) : (
      <Folder className={cn(c, "text-brand")} />
    );
  if (isArchive(name)) return <FileArchive className={cn(c, "text-warn")} />;
  if (isImage(name)) return <FileImage className={cn(c, "text-ok")} />;
  if (/\.jar$/i.test(name)) return <Package className={cn(c, "text-warn")} />;
  if (/\.(txt|log|md)$|\.log\.\d+$/i.test(name))
    return <FileText className={cn(c, "text-muted-foreground")} />;
  if (
    /\.(json|ya?ml|toml|properties|cfg|conf|ini|sh|bat|ps1|js|ts|py|lua|java|kt|xml|mcmeta|json5|snbt)$/i.test(
      name,
    )
  )
    return <FileCode className={cn(c, "text-muted-foreground")} />;
  return <File className={cn(c, "text-muted-foreground")} />;
}
