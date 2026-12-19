/** In-app logo mark, drawn from the same shapes as the app icon. */
export function LogoMark({ size = 28 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 32 32" aria-hidden>
      <defs>
        <linearGradient id="lm-ink" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#232838" />
          <stop offset="1" stopColor="#0e111a" />
        </linearGradient>
        <radialGradient id="lm-glow" cx="0.86" cy="0.1" r="0.8">
          <stop offset="0" stopColor="#ff6200" stopOpacity="0.45" />
          <stop offset="1" stopColor="#ff6200" stopOpacity="0" />
        </radialGradient>
      </defs>
      <rect width="32" height="32" rx="9" fill="url(#lm-ink)" />
      <rect width="32" height="32" rx="9" fill="url(#lm-glow)" />
      <rect x="8.2" y="6.4" width="12.4" height="16" rx="1.8" fill="#18c8f0" transform="rotate(-10 14.4 14.4)" />
      <rect x="11" y="8.6" width="12.4" height="16" rx="1.8" fill="#f4f6fa" transform="rotate(5 17.2 16.6)" />
      <rect x="4.5" y="15.2" width="23" height="2" rx="1" fill="#ff8a3d" />
    </svg>
  );
}
