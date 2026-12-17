// Form pieces the screens share: a labelled field, a native select, a switch row and a
// text area, all on the tokens.
import { type ComponentProps, type ReactNode, useId } from "react";
import { Checkbox } from "@/components/ui/checkbox";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { cn } from "@/lib/cn";

export function Field({
  label,
  help,
  error,
  htmlFor,
  children,
  className,
}: {
  label: ReactNode;
  help?: ReactNode;
  error?: ReactNode;
  htmlFor?: string;
  children: ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("flex flex-col gap-1.5", className)}>
      <Label htmlFor={htmlFor} className="text-sm font-medium">
        {label}
      </Label>
      {children}
      {error ? (
        <p className="text-xs text-danger">{error}</p>
      ) : (
        help && <p className="text-xs text-pretty text-muted-foreground">{help}</p>
      )}
    </div>
  );
}

export function Select({ className, children, ...props }: ComponentProps<"select">) {
  return (
    <select
      className={cn(
        "h-8 w-full min-w-0 rounded-sm border border-input bg-transparent px-2 text-sm transition-[border-color,box-shadow] duration-150 ease-out outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/25 disabled:opacity-50 coarse:h-10 dark:bg-input/30",
        className,
      )}
      {...props}
    >
      {children}
    </select>
  );
}

export function TextArea({ className, ...props }: ComponentProps<"textarea">) {
  return (
    <textarea
      className={cn(
        "min-h-20 w-full rounded-sm border border-input bg-transparent px-2.5 py-2 text-sm transition-[border-color,box-shadow] duration-150 ease-out outline-none placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/25 dark:bg-input/30",
        className,
      )}
      {...props}
    />
  );
}

/** A setting that's on or off: what it does on the left, the switch on the right. */
export function SwitchRow({
  label,
  help,
  checked,
  onChange,
  disabled,
}: {
  label: ReactNode;
  help?: ReactNode;
  checked: boolean;
  onChange: (on: boolean) => void;
  disabled?: boolean;
}) {
  return (
    // Disabled, only its name fades (the switch dims itself): the help under it often says
    // why it's fixed, so it stays as readable as ever.
    // biome-ignore lint/a11y/noLabelWithoutControl: the switch inside is the control
    <label
      className={cn("flex items-start justify-between gap-6 py-3", !disabled && "cursor-pointer")}
    >
      <span className="min-w-0">
        <span className={cn("block text-sm font-medium", disabled && "opacity-60")}>{label}</span>
        {help && (
          <span className="mt-0.5 block text-xs text-pretty text-muted-foreground">{help}</span>
        )}
      </span>
      <Switch
        checked={checked}
        onCheckedChange={(on) => onChange(on)}
        disabled={disabled}
        className="mt-0.5 shrink-0"
      />
    </label>
  );
}

/** A bordered group of rows, divided by hairlines. */
export function Rows({ children, className }: { children: ReactNode; className?: string }) {
  return <div className={cn("divide-y rounded-lg border bg-card px-4", className)}>{children}</div>;
}

/** A checkbox and its words; clicking the words ticks it too (links inside still work). */
export function CheckRow({
  checked,
  onChange,
  children,
  className,
}: {
  checked: boolean;
  onChange: (on: boolean) => void;
  children: ReactNode;
  className?: string;
}) {
  const id = useId();
  return (
    // biome-ignore lint/a11y/useKeyWithClickEvents: the checkbox inside takes the keyboard
    // biome-ignore lint/a11y/noStaticElementInteractions: a bigger target for the checkbox inside
    <div
      className={cn("flex cursor-pointer items-start gap-3 text-sm", className)}
      onClick={(e) => {
        if ((e.target as HTMLElement).closest("[data-slot=checkbox], a")) return;
        onChange(!checked);
      }}
    >
      <Checkbox
        checked={checked}
        onCheckedChange={(v) => onChange(Boolean(v))}
        aria-labelledby={id}
        className="mt-0.5"
      />
      <span id={id}>{children}</span>
    </div>
  );
}
