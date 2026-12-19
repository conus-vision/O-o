import type { MessengerId } from '@shared/types';

interface MessengerIconProps {
  id: MessengerId;
  size?: number;
  className?: string;
}

export const CALM_MESSENGER_COLORS: Record<MessengerId, string> = {
  whatsapp: '#4aa973',
  viber: '#957cc8',
  telegram: '#59a5d4',
  teams: '#7c85cf',
  gmail: '#cf6b62',
  custom: '#c49a52',
};

export function MessengerIcon({ id, size = 15, className = '' }: MessengerIconProps) {
  const color = CALM_MESSENGER_COLORS[id] ?? CALM_MESSENGER_COLORS.custom;

  switch (id) {
    case 'whatsapp':
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 24 24"
          fill="none"
          className={className}
          aria-hidden="true"
        >
          <path
            d="M12 3.2A8.8 8.8 0 0 0 4.4 16.4L3.3 20.7l4.4-1.1A8.8 8.8 0 1 0 12 3.2Z"
            stroke={color}
            strokeWidth="1.75"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <path
            d="M9.6 8.9c-.2-.5-.5-.5-.8-.5h-.6c-.2 0-.6.1-.9.4-.3.3-1.1 1.1-1.1 2.6s1.1 3 1.3 3.2c.2.2 2.2 3.4 5.3 4.6 2.6 1 3.1.8 3.7.7.6-.1 1.8-.7 2-1.5.2-.7.2-1.3.2-1.5-.1-.1-.3-.2-.6-.4l-1.9-.9c-.3-.1-.5-.2-.7.2-.2.3-.8 1-.9 1.1-.2.2-.4.2-.7.1-.3-.2-1.3-.5-2.5-1.5-.9-.8-1.5-1.8-1.7-2.1-.2-.3 0-.5.1-.6l.5-.6c.2-.2.2-.3.3-.5.1-.2 0-.4 0-.5l-.8-1.7Z"
            fill={color}
          />
        </svg>
      );

    case 'telegram':
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 24 24"
          fill="none"
          className={className}
          aria-hidden="true"
        >
          <path
            d="M20.6 4.4 3.4 11.1c-.8.3-.8 1.4.1 1.7l4.3 1.4 1.6 4.8c.2.6 1 .8 1.4.3l2.4-2.4 4.3 3.1c.6.4 1.5.1 1.7-.7l2.5-13.7c.2-.9-.6-1.6-1.1-1.2Z"
            stroke={color}
            strokeWidth="1.7"
            strokeLinejoin="round"
          />
          <path
            d="M7.8 14.2 17.4 8.2"
            stroke={color}
            strokeWidth="1.6"
            strokeLinecap="round"
          />
        </svg>
      );

    case 'viber':
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 24 24"
          fill="none"
          className={className}
          aria-hidden="true"
        >
          <path
            d="M5.5 4.2h13a2.3 2.3 0 0 1 2.3 2.3v9.2a2.3 2.3 0 0 1-2.3 2.3H11l-3.8 2.8v-2.8H5.5a2.3 2.3 0 0 1-2.3-2.3V6.5a2.3 2.3 0 0 1 2.3-2.3Z"
            stroke={color}
            strokeWidth="1.75"
            strokeLinejoin="round"
          />
          <path
            d="M9.1 8.4c.5 2.7 2.4 4.6 5.1 5.1l1.1-1.1c.2-.2.6-.3.9-.1l1.2.6c.3.2.4.6.2.9-.5.9-1.4 1.4-2.4 1.2-3.5-.6-6.2-3.3-6.8-6.8-.2-1 .3-1.9 1.2-2.4.3-.2.7-.1.9.2l.6 1.2c.2.3.1.7-.1.9l-1.1 1.1"
            stroke={color}
            strokeWidth="1.5"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <path
            d="M13.5 7.4a3.2 3.2 0 0 1 2.9 2.9"
            stroke={color}
            strokeWidth="1.5"
            strokeLinecap="round"
          />
        </svg>
      );

    case 'teams':
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 24 24"
          fill="none"
          className={className}
          aria-hidden="true"
        >
          <rect
            x="3"
            y="6.5"
            width="10.5"
            height="10.5"
            rx="1.8"
            stroke={color}
            strokeWidth="1.75"
          />
          <path
            d="M6.2 9.8h4.1M8.25 9.8v4.3"
            stroke={color}
            strokeWidth="1.75"
            strokeLinecap="round"
          />
          <circle cx="17.3" cy="8.5" r="2.2" stroke={color} strokeWidth="1.6" />
          <path
            d="M13.8 17.2h5.2a1.7 1.7 0 0 0 1.7-1.7v-1.2a2.2 2.2 0 0 0-2.2-2.2h-4.7"
            stroke={color}
            strokeWidth="1.6"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      );

    case 'gmail':
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 24 24"
          fill="none"
          className={className}
          aria-hidden="true"
        >
          <rect
            x="3.2"
            y="5.2"
            width="17.6"
            height="13.6"
            rx="1.8"
            stroke={color}
            strokeWidth="1.75"
          />
          <path
            d="M4.2 6.6 12 12.6l7.8-6"
            stroke={color}
            strokeWidth="1.75"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      );

    default:
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 24 24"
          fill="none"
          className={className}
          aria-hidden="true"
        >
          <circle cx="12" cy="12" r="2.3" fill={color} />
          <path
            d="M7.8 16.2a6 6 0 0 1 0-8.4M16.2 7.8a6 6 0 0 1 0 8.4M4.9 19.1a10 10 0 0 1 0-14.2M19.1 4.9a10 10 0 0 1 0 14.2"
            stroke={color}
            strokeWidth="1.6"
            strokeLinecap="round"
          />
        </svg>
      );
  }
}
