/**
 * The UNSUPPORTED_ mark: a file glyph with an X struck through it, framed by
 * the registration marks used across unsupported.one.
 */
export function Logo({ size = 32 }: { size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 32 32"
      fill="none"
      xmlns="http://www.w3.org/2000/svg"
      aria-hidden="true"
    >
      {/* Registration marks, one per corner. */}
      <path
        d="M1 7V1h6M25 1h6v6M31 25v6h-6M7 31H1v-6"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinecap="square"
      />
      {/* File with a folded corner. */}
      <path
        d="M9 7h9l5 5v13H9z"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinejoin="round"
      />
      {/* Operation not supported. */}
      <path
        d="m13 14 6 6M19 14l-6 6"
        stroke="var(--color-spray, #ff1f8f)"
        strokeWidth="2.5"
        strokeLinecap="square"
      />
    </svg>
  );
}
