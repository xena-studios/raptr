// The settings popup: over whatever screen you're on, blurring it, nearly window-sized
// (the whole window when it's small). Esc, the backdrop or ✕ close it.
import { Dialog as DialogPrimitive } from "@base-ui/react/dialog";
import { lazy, Suspense, useEffect } from "react";
import { Loading } from "@/components/empty";
import { TOPBAR } from "@/lib/chrome";
import { closeSettings, settingsClosed, useSettingsSection } from "@/lib/settings-modal";

const SettingsPanel = lazy(() =>
  import("@/routes/settings").then((m) => ({ default: m.SettingsPanel })),
);

export function SettingsModal() {
  const section = useSettingsSection();
  useEffect(() => {
    if (section === undefined) settingsClosed();
  }, [section]);
  return (
    <DialogPrimitive.Root open={section !== undefined} onOpenChange={(o) => !o && closeSettings()}>
      <DialogPrimitive.Portal>
        <DialogPrimitive.Backdrop className="fixed inset-0 z-50 bg-background/60 backdrop-blur-[4px] transition-opacity duration-200 data-ending-style:opacity-0 data-starting-style:opacity-0" />
        <DialogPrimitive.Viewport
          style={{ paddingTop: `max(1.5rem, ${TOPBAR}px)` }}
          className="fixed inset-0 z-50 flex items-center justify-center sm:p-6 lg:p-10"
        >
          <DialogPrimitive.Popup
            aria-label="Settings"
            className="flex size-full flex-col overflow-hidden bg-background shadow-2xl outline-none transition-[opacity,scale] duration-150 ease-out data-ending-style:scale-[0.985] data-ending-style:opacity-0 data-starting-style:scale-[0.985] data-starting-style:opacity-0 sm:max-h-[52rem] sm:max-w-[68rem] sm:rounded-2xl sm:border"
          >
            {section !== undefined && (
              <Suspense
                fallback={
                  <div className="p-8">
                    <Loading />
                  </div>
                }
              >
                <SettingsPanel section={section} onClose={closeSettings} />
              </Suspense>
            )}
          </DialogPrimitive.Popup>
        </DialogPrimitive.Viewport>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  );
}
