// Which editor language a file is, from its name, and what people call it. Kept apart
// from the editor itself so the status bar can say it without loading Monaco.

/** By extension: [Monaco's language, the name shown]. */
const BY_EXTENSION: Record<string, [string, string]> = {
  properties: ["ini", "Properties"],
  cfg: ["ini", "Config"],
  conf: ["ini", "Config"],
  ini: ["ini", "INI"],
  lang: ["ini", "Lang"],
  toml: ["ini", "TOML"],
  yml: ["yaml", "YAML"],
  yaml: ["yaml", "YAML"],
  json: ["json", "JSON"],
  json5: ["json", "JSON5"],
  mcmeta: ["json", "JSON"],
  sh: ["shell", "Shell"],
  bash: ["shell", "Shell"],
  bat: ["bat", "Batch"],
  cmd: ["bat", "Batch"],
  ps1: ["powershell", "PowerShell"],
  js: ["javascript", "JavaScript"],
  mjs: ["javascript", "JavaScript"],
  cjs: ["javascript", "JavaScript"],
  ts: ["typescript", "TypeScript"],
  py: ["python", "Python"],
  lua: ["lua", "Lua"],
  java: ["java", "Java"],
  kt: ["kotlin", "Kotlin"],
  kts: ["kotlin", "Kotlin"],
  xml: ["xml", "XML"],
  md: ["markdown", "Markdown"],
  html: ["html", "HTML"],
  css: ["css", "CSS"],
  sql: ["sql", "SQL"],
};

export function languageOf(path: string): { id: string; label: string } {
  const name = path.toLowerCase().split("/").at(-1) ?? "";
  if (name === "dockerfile") return { id: "dockerfile", label: "Dockerfile" };
  const [id, label] = BY_EXTENSION[name.split(".").at(-1) ?? ""] ?? ["plaintext", "Plain text"];
  return { id, label };
}
