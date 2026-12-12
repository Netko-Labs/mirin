import { useId } from "react";
import { appName } from "@/shared/site";

/**
 * Kome — a bowl of rice with a face, the logo and the mascot. This is the
 * compact mark for nav and footer sizes: mound, eyes, cyan rim, steel bowl,
 * foot. The full illustration (steam, hands on the rim, blush) is
 * `public/kome.svg`; it turns to mush below ~48px, so do not inline it here.
 *
 * The gradient id comes from `useId` rather than a constant: two Kome on one
 * page with the same id make the second one resolve the first's gradient.
 */
export function Kome({
  size = 22,
  className,
}: {
  size?: number;
  className?: string;
}): React.JSX.Element {
  const steelId = useId();

  return (
    <svg
      width={size}
      height={size}
      viewBox="22 40 212 212"
      fill="none"
      className={className}
      style={{ width: size, height: size, flexShrink: 0 }}
      aria-hidden="true"
    >
      <defs>
        <linearGradient id={steelId}>
          <stop stopColor="#55607a" />
          <stop offset=".12" stopColor="#bbc6dd" />
          <stop offset=".3" stopColor="#ffffff" />
          <stop offset=".55" stopColor="#acb9d1" />
          <stop offset=".8" stopColor="#ffffff" />
          <stop offset="1" stopColor="#55607a" />
        </linearGradient>
      </defs>
      <g stroke="#080b14" strokeWidth="9" strokeLinecap="round" strokeLinejoin="round">
        <path
          fill="#f8fbff"
          d="M40 151c-12-21-2-42 13-47-2-18 11-30 26-30 4-16 20-25 35-20 16-13 43-7 50 10 19-3 34 11 34 28 15 5 22 20 18 32 5 6 6 19 1 27Z"
        />
        <path fill="#60e4ff" d="M90 209h76l6 17c-3 9-85 9-88 0Z" />
        <path fill={`url(#${steelId})`} d="M30 145c4 45 43 72 98 72s94-27 98-72Z" />
        <path
          fill="#60e4ff"
          d="M31 133c51 9 143 9 194 0 13-2 14 19 1 21-51 10-145 10-196 0-13-2-12-23 1-21Z"
        />
        <g fill="#080b14" stroke="none">
          <ellipse cx="98" cy="106" rx="10" ry="15" />
          <ellipse cx="158" cy="106" rx="10" ry="15" />
        </g>
      </g>
    </svg>
  );
}

/** Kome plus the wordmark, for a nav slot. */
export function KomeWordmark(): React.JSX.Element {
  return (
    <span className="inline-flex items-center gap-2">
      <Kome size={32} />
      <span className="text-[19px] font-bold tracking-[-0.045em]">{appName}</span>
    </span>
  );
}
