import type { TrayStatus } from '@shared/types';

interface EyesLogoProps {
  status: TrayStatus;
  size?: number;
}

export function EyesLogo({ status, size = 38 }: EyesLogoProps) {
  const isVip = status === 'vip';
  const isUnread = status === 'unread';
  const isSnoozed = status === 'snoozed';

  const bgStart = isVip
    ? '#4c1d3d'
    : isUnread
      ? '#172e54'
      : isSnoozed
        ? '#262936'
        : '#1b2033';

  const bgEnd = isVip
    ? '#881337'
    : isUnread
      ? '#1d4ed8'
      : isSnoozed
        ? '#333849'
        : '#272f4a';

  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 64 64"
      className={`o-o-eyes-svg o-o-eyes-${status}`}
      aria-label="O!o!"
    >
      <defs>
        <linearGradient id={`o-o-bg-${status}`} x1="0" y1="0" x2="1" y2="1">
          <stop offset="0%" stopColor={bgStart} />
          <stop offset="100%" stopColor={bgEnd} />
        </linearGradient>
      </defs>
      <rect x="3" y="3" width="58" height="58" rx="16" fill={`url(#o-o-bg-${status})`} />

      {isSnoozed ? (
        <>
          <rect x="13" y="33" width="16" height="4.5" rx="2.2" fill="#cbd5e1" />
          <rect x="36" y="34" width="14" height="4" rx="2" fill="#cbd5e1" />
          <circle cx="50" cy="16" r="6" fill="#818cf8" />
        </>
      ) : (
        <>
          {/* Left big O eye */}
          <circle
            cx="22"
            cy="34"
            r={isVip ? 13 : isUnread ? 12 : 10.5}
            fill={status === 'idle' ? '#cbd5e1' : '#ffffff'}
          />
          <circle
            cx={isVip ? 23.5 : 22.5}
            cy={isVip ? 33.5 : 34.5}
            r={isVip ? 6 : 5}
            fill="#0f172a"
          />
          <circle cx={isVip ? 25.5 : 24.5} cy="31.5" r="2.1" fill="#ffffff" />

          {/* Right smaller o eye */}
          <circle
            cx="43.5"
            cy="36"
            r={isVip ? 9.5 : isUnread ? 9 : 8}
            fill={status === 'idle' ? '#cbd5e1' : '#ffffff'}
          />
          <circle
            cx={isVip ? 42.5 : 43}
            cy={isVip ? 35.5 : 36.5}
            r={isVip ? 4.5 : 3.8}
            fill="#0f172a"
          />
          <circle cx="44" cy="34" r="1.6" fill="#ffffff" />

          {/* Alert badge dot */}
          {isUnread && <circle cx="50" cy="15" r="7.5" fill="#f59e0b" />}
          {isVip && (
            <>
              <circle cx="50" cy="15" r="9" fill="#f43f5e" className="o-o-pulse-dot" />
              <circle cx="50" cy="15" r="3" fill="#ffffff" />
            </>
          )}
        </>
      )}
    </svg>
  );
}
