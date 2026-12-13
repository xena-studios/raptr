// TEMPORARY until the generated LOCAL_ONLY lands from the engine branch.
import type { MethodName } from "@raptr/protocol";

export const LOCAL_ONLY: ReadonlySet<MethodName> = new Set<MethodName>([
  "show_window",
  "open_path",
  "ask_ai",
  "ai_tool_setup",
  "files_import",
  "files_export",
  "import_server",
  "egg_import",
  "egg_export",
]);
