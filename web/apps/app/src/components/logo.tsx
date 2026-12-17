import { cn } from "@/lib/cn";

// The claw R (assets/brand/source/claw-r.svg), in the current colour.
export function Logo({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 512 512" aria-hidden="true" className={className}>
      <path
        fill="currentColor"
        fillRule="evenodd"
        transform="translate(-14.4 452.8) scale(0.536)"
        d="M81.8 0V-687.4H605.6Q681.1 -687.4 730.8 -657.2Q780.5 -626.9 805.3 -576.9Q830.2 -526.8 830.2 -466.8Q830.2 -401.2 799.4 -348.2Q768.5 -295.3 708.3 -264.9C845 -205 925 -95 935 40C880 -50 780 -150 600 -195L512.7 -232.4H278.7V0Z M278.7 -378H548.1Q584.8 -378 606.8 -400.7Q628.8 -423.4 628.8 -461.3Q628.8 -486.5 619 -504.2Q609.1 -521.9 591.1 -531.3Q573.1 -540.7 548.1 -540.7H278.7Z"
      />
    </svg>
  );
}

// "RAPTR" outlined, so no font is loaded for it. The earlier cut: the master
// (assets/brand/source/wordmark.svg) sets the last R 24 units further from the T.
const WORDMARK =
  "M81.8 0V-687.4H605.6Q681.1 -687.4 730.8 -657.2Q780.5 -626.9 805.3 -576.9Q830.2 -526.8 830.2 -466.8Q830.2 -401.2 799.4 -348.2Q768.5 -295.3 708.3 -264.9L848.2 0H626.9L512.7 -232.4H278.7V0ZM278.7 -378H548.1Q584.8 -378 606.8 -400.7Q628.8 -423.4 628.8 -461.3Q628.8 -486.5 619 -504.2Q609.1 -521.9 591.1 -531.3Q573.1 -540.7 548.1 -540.7H278.7ZM954.2 0 1269.9 -687.4H1492.9L1808.7 0H1596.5L1547.7 -112.7H1205.2L1156.8 0ZM1266.5 -257.6H1486.4L1427.5 -398.7Q1423.5 -408.6 1417 -425.5Q1410.4 -442.4 1403.4 -461.7Q1396.5 -481 1390.3 -498.3Q1384.2 -515.6 1380.6 -525.5H1373.4Q1366.7 -507 1357.7 -483Q1348.7 -459 1340.3 -436.3Q1331.8 -413.5 1325.4 -398.4ZM1963.8 0V-687.4H2451.6Q2519.9 -687.4 2570.3 -658Q2620.8 -628.6 2648.7 -576.5Q2676.5 -524.4 2676.5 -455.7Q2676.5 -386.4 2648.1 -333.6Q2619.7 -280.8 2568.6 -251.6Q2517.6 -222.4 2449.4 -222.4H2160.7V0ZM2160.7 -369.7H2396.8Q2441.1 -369.7 2464.1 -391.9Q2487.1 -414 2487.1 -454.8Q2487.1 -482.4 2476.8 -501.2Q2466.5 -519.9 2446.5 -529.9Q2426.6 -539.8 2396.8 -539.8H2160.7ZM3043.1 0V-528.3H2766.2V-687.4H3516.9V-528.3H3240V0ZM3622.9 0V-687.4H4146.7Q4222.2 -687.4 4271.9 -657.2Q4321.6 -626.9 4346.4 -576.9Q4371.3 -526.8 4371.3 -466.8Q4371.3 -401.2 4340.5 -348.2Q4309.6 -295.3 4249.4 -264.9L4389.3 0H4168L4053.8 -232.4H3819.8V0ZM3819.8 -378H4089.2Q4125.9 -378 4147.9 -400.7Q4169.9 -423.4 4169.9 -461.3Q4169.9 -486.5 4160.1 -504.2Q4150.2 -521.9 4132.2 -531.3Q4114.2 -540.7 4089.2 -540.7H3819.8Z";

// The running raptor (assets/brand/source/raptor.svg), wide, so it only goes beside the wordmark.
const DINO =
  "M2 14.5 C14 14.2 28 13.6 40 12.4 C47 11.8 55 12.6 60 14.4 C64 13.2 66.5 7.5 71 6 C75 4.6 79 4.4 83 5.6 C87 6.6 91 7.8 93.5 9 C94.3 9.4 94 10.6 93 10.6 L81.5 11.8 L89.5 13 C90.3 13.1 90.2 14.3 89.4 14.4 C85 15.2 79 15.4 75.5 16.2 C71.5 17.5 68.4 21.5 67.4 25.6 L72 29.4 L75.6 33.4 L73.8 33.2 L71 30.8 L73.2 33.8 L71.6 33.6 L69.4 31.2 L63.4 29.2 C60.5 29 57.5 28.4 55.4 28.2 C58.5 30.5 61.6 33.4 61.2 36.6 L57.2 42.4 L63.6 46.2 C64.4 46.8 64.2 48 63.2 48 L55.8 48 C54.4 47.6 53.2 46.4 52.6 44.8 C53.6 45.6 54.4 46 55.2 46.1 L53.2 42.8 L56.6 37.4 C56.6 34.4 53 31.8 50.4 31 C49 33.5 47.6 37.6 46 40.6 L39 44.4 L31.8 47.9 C30.8 48 30.3 47.1 31 46.6 L36.8 42.2 L42.4 38 C43.2 34 43.2 29 41 25.2 C38.4 21.4 34 19.6 28 18.2 C19 16.6 10 15.9 2 15.6 C1.3 15.5 1.3 14.6 2 14.5 Z M76.2 8 L80.8 7.2 C80.6 8.4 79.8 9.2 78.8 9.4 Z";

export function Dino({ className }: { className?: string }) {
  return (
    <svg viewBox="0 3 96 46" aria-hidden="true" className={className}>
      <path fill="currentColor" fillRule="evenodd" d={DINO} />
    </svg>
  );
}

// The full logo: the raptor in brand red beside "RAPTR". `lg` is for standalone screens
// such as signing in.
export function Wordmark({ size = "sm", label }: { size?: "sm" | "lg"; label?: string }) {
  const lg = size === "lg";
  return (
    <span className={lg ? "inline-flex items-center gap-3" : "inline-flex items-center gap-2.5"}>
      <Dino className={lg ? "h-9 w-auto shrink-0 text-brand" : "h-7 w-auto shrink-0 text-brand"} />
      <svg
        viewBox="80 -688 4310 688"
        role="img"
        aria-label="Raptr"
        className={lg ? "h-4.5 w-auto text-foreground" : "h-3.5 w-auto text-foreground"}
      >
        <path fill="currentColor" d={WORDMARK} />
      </svg>
      {label && (
        // Which part of Raptr this is, as the docs show "Docs": a rule, then a mono label.
        <span
          className={cn(
            "border-l border-border pl-3 font-mono font-medium tracking-[0.08em] text-muted-foreground uppercase",
            lg ? "ml-0.5 text-sm" : "text-xs",
          )}
        >
          {label}
        </span>
      )}
    </span>
  );
}
