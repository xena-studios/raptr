// Raptr Cloud: accounts, organisations, pairing and remote access for Raptr engines.
// Release 2 (docs/ROADMAP.md). For now it only answers /health, so the deploy path and
// the layout exist before the features do.
import { Hono } from "hono";

const app = new Hono();

app.get("/health", (c) => c.json({ ok: true, service: "raptr-cloud" }));

app.all("*", (c) => c.json({ error: "Raptr Cloud arrives in Raptr 2." }, 501));

export default app;
