// The web app (cloud.raptr.dev) has no engine of its own: every server is on a machine
// reached through Raptr Cloud. The screens still ask "this computer" for a few app-level
// things (the look, the text size, the machines list), so this small stand-in answers
// those from the browser's storage and has no servers. Anything else says it needs the
// desktop app.
import {
  ErrorCode,
  type Event,
  OWNER_CALLER,
  RpcError,
  type SubscribeParams,
  type Transport,
  type Unsubscribe,
} from "@raptr/protocol";

const KEY = "raptr.web.settings";

/** The settings the web app keeps (the rest are the desktop app's). */
const DEFAULTS: Record<string, unknown> = {
  theme: "system",
  theme_style: "standard",
  text_size: 16,
  collapsed_groups: [],
};

function load(): Record<string, unknown> {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
  } catch {
    return { ...DEFAULTS };
  }
}

function save(settings: Record<string, unknown>): void {
  try {
    localStorage.setItem(KEY, JSON.stringify(settings));
  } catch {
    // Not remembered.
  }
}

export function webLocal(version: string): Transport {
  return {
    async call(method: string, params: object): Promise<unknown> {
      switch (method) {
        case "hello":
          return {
            app: "raptr",
            version,
            protocol: 1,
            window: false,
            pid: 0,
            data_dir: "",
            methods: ["hello", "settings_get", "settings_set"],
            machine: { name: "browser", os: "web", arch: "" },
            link_machine_id: null,
            caller: OWNER_CALLER,
          };
        case "settings_get":
          return { data_dir: "", settings: load() };
        case "settings_set": {
          const next = { ...load() };
          for (const [k, v] of Object.entries(params))
            if (k in DEFAULTS && v !== undefined && v !== null) next[k] = v;
          save(next);
          return { data_dir: "", settings: next };
        }
        case "machines_list":
        case "list_servers":
        case "db_hosts_list":
          return [];
        default:
          throw new RpcError(ErrorCode.Failed, "That needs the Raptr desktop app.");
      }
    },
    subscribe(_filter: SubscribeParams, _onEvent: (event: Event) => void): Unsubscribe {
      return () => {};
    },
  };
}
