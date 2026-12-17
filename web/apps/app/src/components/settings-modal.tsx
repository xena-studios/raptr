// The settings popup: over whatever screen you're on, blurring it, nearly window-sized
// (the whole window when it's small). Esc, the backdrop or ✕ close it.
import { Dialog as DialogPrimitive } from "@base-ui/react/dialog";
import { X } from "lucide-react";
import { Suspense, useEffect } from "react";
import { ErrorBoundary } from "@/components/error-boundary";
import { SettingsSkeleton } from "@/components/skeleton";
import { TOPBAR } from "@/lib/chrome";
import { SettingsPanel } from "@/lib/chunks";
import { inDesktop } from "@/lib/raptr";
import { closeSettings, settingsClosed, useSettingsSection } from "@/lib/settings-modal";
import { Crashed } from "@/routes/not-found";

export function SettingsModal() {
  const section = useSettingsSection();
  useEffect(() => {
    if (section === undefined) settingsClosed();
  }, [section]);
  return (
    <DialogPrimitive.Root open={section !== undefined} onOpenChange={(o) => !o && closeSettings()}>
      <DialogPrimitive.Portal>
        {/* No backdrop blur: see DialogOverlay in ui/dialog.tsx. */}
        <DialogPrimitive.Backdrop className="fixed inset-0 z-50 bg-black/35 transition-opacity duration-200 ease-out data-ending-style:opacity-0 data-ending-style:duration-150 data-starting-style:opacity-0 dark:bg-black/60" />
        <DialogPrimitive.Viewport
          // The desktop window keeps its title strip (the window buttons) clear; a phone
          // gets the whole screen, inside its safe area.
          style={inDesktop ? { paddingTop: `max(1.5rem, ${TOPBAR}px)` } : undefined}
          className="fixed inset-0 z-50 flex items-center justify-center pt-[env(safe-area-inset-top)] pb-[env(safe-area-inset-bottom)] sm:p-6 lg:p-10"
        >
          <DialogPrimitive.Popup
            aria-label="Settings"
            className="flex size-full flex-col overflow-hidden bg-background shadow-2xl outline-none transition-[opacity,scale] duration-200 ease-out data-ending-style:scale-[0.985] data-ending-style:opacity-0 data-ending-style:duration-150 data-starting-style:scale-[0.985] data-starting-style:opacity-0 sm:max-h-[52rem] sm:max-w-[68rem] sm:rounded-2xl sm:border"
          >
            {section !== undefined && (
              // A bug in a section (or its code not loading) stays in here.
              <ErrorBoundary
                fallback={(error, reset) => (
                  <div className="relative h-full">
                    <DialogPrimitive.Close
                      aria-label="Close the settings"
                      className="absolute top-3 right-3 grid size-8 place-items-center rounded-sm text-muted-foreground hover:bg-muted hover:text-foreground"
                    >
                      <X className="size-4" aria-hidden="true" />
                    </DialogPrimitive.Close>
                    <Crashed error={error} reset={reset} />
                  </div>
                )}
              >
                <Suspense fallback={<SettingsSkeleton />}>
                  <SettingsPanel section={section} onClose={closeSettings} />
                </Suspense>
              </ErrorBoundary>
            )}
          </DialogPrimitive.Popup>
        </DialogPrimitive.Viewport>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  );
}
