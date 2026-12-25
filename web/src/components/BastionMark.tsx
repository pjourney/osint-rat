type Props = {
  size?: number;
};

/** Geometric Bastion shield used in the rail, token gate, and help chrome. */
export function BastionMark({ size = 28 }: Props) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 32 32"
      aria-hidden="true"
      focusable="false"
    >
      <rect width="32" height="32" rx="3" fill="#0b0f14" />
      <path
        fill="#2d72d2"
        d="M16 2.6 27.4 7.5v8.4c0 6.7-4.7 11.8-11.4 13.6C9.3 27.7 4.6 22.6 4.6 15.9V7.5L16 2.6Z"
      />
      <path
        fill="#11161d"
        d="M16 5.3 24.8 9.1v6.7c0 5.2-3.6 9.2-8.8 10.7-5.2-1.5-8.8-5.5-8.8-10.7V9.1L16 5.3Z"
      />
      <path fill="#2d72d2" d="M9.2 11.8h2.5v2.7H9.2zm5.15 0h2.5v2.7h-2.5zm5.15 0h2.5v2.7h-2.5z" />
      <path fill="#2d72d2" d="M12.9 16.4h6.2v7.4h-6.2z" />
      <path fill="#11161d" d="M14.5 18.1h3v5.7h-3z" />
    </svg>
  );
}
