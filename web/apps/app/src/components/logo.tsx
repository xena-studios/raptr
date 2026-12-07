// Raptr's mark (assets/icons/mark.svg), in the current colour.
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

export function Wordmark() {
  return (
    <span className="inline-flex items-center gap-1.5 text-brand">
      <Logo className="size-4" />
      <span className="font-mono text-[0.7rem] font-semibold tracking-[0.32em]">RAPTR</span>
    </span>
  );
}
