// SPDX-License-Identifier: MIT

/**
 * AppShell 线性图标集（E2S2）。统一 24×24 viewBox、1.5px 描边、currentColor，
 * 符合 DESIGN.md「线性图标统一 1.5px 描边」。仅承载导航/外壳所需的最小集合，不引图标库。
 */
import type { SVGProps } from 'react';

type IconProps = SVGProps<SVGSVGElement>;

function Base({ children, ...rest }: IconProps & { children: React.ReactNode }): React.JSX.Element {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.5}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
      {...rest}
    >
      {children}
    </svg>
  );
}

export function ChatIcon(props: IconProps): React.JSX.Element {
  return (
    <Base {...props}>
      <path d="M21 12a8 8 0 0 1-11.6 7.1L4 20l1-4.6A8 8 0 1 1 21 12Z" />
      <path d="M8.5 11.5h.01M12 11.5h.01M15.5 11.5h.01" />
    </Base>
  );
}

export function AgentIcon(props: IconProps): React.JSX.Element {
  return (
    <Base {...props}>
      <rect x="5" y="7" width="14" height="11" rx="2.5" />
      <path d="M12 7V4M9 12h.01M15 12h.01M9 15h6" />
      <path d="M3 12v3M21 12v3" />
    </Base>
  );
}

export function BoardIcon(props: IconProps): React.JSX.Element {
  return (
    <Base {...props}>
      <rect x="3.5" y="4.5" width="17" height="15" rx="2" />
      <path d="M9.5 4.5v15M14.5 4.5v15" />
    </Base>
  );
}

export function KnowledgeIcon(props: IconProps): React.JSX.Element {
  return (
    <Base {...props}>
      <path d="M4 5.5A2.5 2.5 0 0 1 6.5 3H20v15H6.5A2.5 2.5 0 0 0 4 20.5v-15Z" />
      <path d="M4 20.5A2.5 2.5 0 0 1 6.5 18H20" />
      <path d="M8 7.5h8M8 11h5" />
    </Base>
  );
}

export function MarketIcon(props: IconProps): React.JSX.Element {
  return (
    <Base {...props}>
      <path d="M4 9.5 5.5 4.5h13L20 9.5" />
      <path d="M4.5 9.5h15V19a1.5 1.5 0 0 1-1.5 1.5H6A1.5 1.5 0 0 1 4.5 19V9.5Z" />
      <path d="M9.5 13.5h5" />
    </Base>
  );
}

export function DeviceIcon(props: IconProps): React.JSX.Element {
  return (
    <Base {...props}>
      <rect x="3" y="4.5" width="14" height="11" rx="2" />
      <path d="M8 20h4M10 15.5V20" />
      <rect x="18" y="9.5" width="3.5" height="7" rx="1.2" />
    </Base>
  );
}

export function SettingsIcon(props: IconProps): React.JSX.Element {
  return (
    <Base {...props}>
      <circle cx="12" cy="12" r="3" />
      <path d="M19.4 15a1.6 1.6 0 0 0 .32 1.76l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.6 1.6 0 0 0-2.72 1.14V21a2 2 0 1 1-4 0v-.09A1.6 1.6 0 0 0 6.6 19.6l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06A1.6 1.6 0 0 0 4.4 14H4.3a2 2 0 1 1 0-4h.09A1.6 1.6 0 0 0 5.8 7.6l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.6 1.6 0 0 0 1.76.32H10.5a1.6 1.6 0 0 0 1-1.5V3.3a2 2 0 1 1 4 0v.09a1.6 1.6 0 0 0 2.72 1.14l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.6 1.6 0 0 0-.32 1.76V10.5a1.6 1.6 0 0 0 1.5 1h.09a2 2 0 1 1 0 4h-.09a1.6 1.6 0 0 0-1.5 1Z" />
    </Base>
  );
}

export function MenuIcon(props: IconProps): React.JSX.Element {
  return (
    <Base {...props}>
      <path d="M4 7h16M4 12h16M4 17h16" />
    </Base>
  );
}

export function PanelIcon(props: IconProps): React.JSX.Element {
  return (
    <Base {...props}>
      <rect x="3.5" y="4.5" width="17" height="15" rx="2" />
      <path d="M9.5 4.5v15" />
    </Base>
  );
}

export function ChevronIcon({
  flipped = false,
  ...props
}: IconProps & { flipped?: boolean }): React.JSX.Element {
  return (
    <Base {...props} style={{ transform: flipped ? 'rotate(180deg)' : undefined, ...props.style }}>
      <path d="m15 6-6 6 6 6" />
    </Base>
  );
}
