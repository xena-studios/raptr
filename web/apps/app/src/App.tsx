// The app's frame arrives in phase 3 of the roadmap (sidebar, server page, settings);
// until then this is the window you see when the shell starts.
export function App() {
  return (
    <main className="grid h-dvh place-items-center bg-bg text-text">
      <div className="text-center">
        <p className="font-mono text-sm tracking-[0.3em] text-accent">RAPTR</p>
        <h1 className="mt-3 text-2xl font-bold">Game servers on your own computer</h1>
        <p className="mt-2 font-mono text-xs text-text-muted">[ BEING BUILT ]</p>
      </div>
    </main>
  );
}
