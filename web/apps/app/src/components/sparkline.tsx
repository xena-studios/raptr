import { useId } from "react";

/** A small line of recent values; gaps (null) break the line. */
export function Sparkline({
  values,
  max,
  className,
}: {
  values: (number | null)[];
  max?: number;
  className?: string;
}) {
  const gradient = useId();
  const w = 120;
  const h = 32;
  const top = Math.max(max ?? 0, ...values.map((v) => v ?? 0), 1);
  const n = Math.max(values.length - 1, 1);
  const segments: string[] = [];
  let current = "";
  values.forEach((v, i) => {
    if (v == null) {
      if (current) segments.push(current);
      current = "";
      return;
    }
    const x = (i / n) * w;
    const y = h - 2 - (v / top) * (h - 4);
    current += `${current ? "L" : "M"}${x.toFixed(1)},${y.toFixed(1)}`;
  });
  if (current) segments.push(current);
  return (
    <svg
      viewBox={`0 0 ${w} ${h}`}
      preserveAspectRatio="none"
      className={className}
      aria-hidden="true"
    >
      <defs>
        <linearGradient id={gradient} x1="0" x2="0" y1="0" y2="1">
          <stop offset="0" stopColor="currentColor" stopOpacity="0.25" />
          <stop offset="1" stopColor="currentColor" stopOpacity="0" />
        </linearGradient>
      </defs>
      {segments.map((d) => (
        <g key={d}>
          <path d={`${d}V${h}H${d.slice(1, d.indexOf(","))}Z`} fill={`url(#${gradient})`} />
          <path
            d={d}
            fill="none"
            stroke="currentColor"
            strokeWidth="1.5"
            vectorEffect="non-scaling-stroke"
          />
        </g>
      ))}
    </svg>
  );
}
