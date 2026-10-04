/** Inline icon set. No icon font, no network, no CDN. */

interface IconProps {
  size?: number;
  className?: string;
}

function svgProps({ size = 18, className }: IconProps) {
  return {
    width: size,
    height: size,
    viewBox: '0 0 24 24',
    fill: 'none',
    stroke: 'currentColor',
    strokeWidth: 1.7,
    strokeLinecap: 'round' as const,
    strokeLinejoin: 'round' as const,
    className,
    'aria-hidden': true,
    focusable: false,
  };
}

export function SearchIcon({ size, className }: IconProps) {
  return (
    <svg {...svgProps({ size, className })}>
      <circle cx="11" cy="11" r="7" />
      <path d="m20 20-3.6-3.6" />
    </svg>
  );
}

export function ClearIcon({ size, className }: IconProps) {
  return (
    <svg {...svgProps({ size, className })}>
      <circle cx="12" cy="12" r="9" opacity="0.55" />
      <path d="m9 9 6 6M15 9l-6 6" />
    </svg>
  );
}

export function ScanIcon({ size, className }: IconProps) {
  return (
    <svg {...svgProps({ size, className })}>
      <path d="M4 9V6.5A2.5 2.5 0 0 1 6.5 4H9M15 4h2.5A2.5 2.5 0 0 1 20 6.5V9M20 15v2.5a2.5 2.5 0 0 1-2.5 2.5H15M9 20H6.5A2.5 2.5 0 0 1 4 17.5V15" />
      <rect x="9" y="9.5" width="6" height="5" rx="1" />
    </svg>
  );
}

export function FolderIcon({ size, className }: IconProps) {
  return (
    <svg {...svgProps({ size, className })}>
      <path d="M3 7.5A2 2 0 0 1 5 5.5h3.6a2 2 0 0 1 1.5.7l1 1.2H19a2 2 0 0 1 2 2v7.1a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
      <path d="M19 13h-6a2 2 0 0 0 0 4h6" opacity="0" />
    </svg>
  );
}

export function FolderPlusIcon({ size, className }: IconProps) {
  return (
    <svg {...svgProps({ size, className })}>
      <path d="M3 7.5A2 2 0 0 1 5 5.5h3.6a2 2 0 0 1 1.5.7l1 1.2H19a2 2 0 0 1 2 2v7.1a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
      <path d="M12 10.5v5M9.5 13h5" />
    </svg>
  );
}

export function BackpackIcon({ size, className }: IconProps) {
  return (
    <svg {...svgProps({ size, className })}>
      <rect x="4" y="8" width="16" height="11" rx="2.5" />
      <path d="M9 8V6.5A2.5 2.5 0 0 1 11.5 4h1A2.5 2.5 0 0 1 15 6.5V8" />
      <path d="M4 13h16" />
      <rect x="10" y="11.5" width="4" height="3" rx="1" opacity="0.8" />
    </svg>
  );
}

export function GearIcon({ size, className }: IconProps) {
  return (
    <svg {...svgProps({ size, className })}>
      <circle cx="12" cy="12" r="3" />
      <path d="M12 3v2.2M12 18.8V21M21 12h-2.2M5.2 12H3M18.4 5.6l-1.6 1.6M7.2 16.8l-1.6 1.6M18.4 18.4l-1.6-1.6M7.2 7.2 5.6 5.6" />
    </svg>
  );
}

export function PauseIcon({ size, className }: IconProps) {
  return (
    <svg {...svgProps({ size, className })}>
      <rect x="7" y="5" width="3.4" height="14" rx="1.4" />
      <rect x="13.6" y="5" width="3.4" height="14" rx="1.4" />
    </svg>
  );
}

export function PlayIcon({ size, className }: IconProps) {
  return (
    <svg {...svgProps({ size, className })}>
      <path d="M7.5 5.6 18 12 7.5 18.4z" />
    </svg>
  );
}

export function DownloadIcon({ size, className }: IconProps) {
  return (
    <svg {...svgProps({ size, className })}>
      <path d="M12 4v10" />
      <path d="m8 10.5 4 4 4-4" />
      <path d="M5 19h14" />
    </svg>
  );
}

export function MoreIcon({ size, className }: IconProps) {
  return (
    <svg {...svgProps({ size, className })}>
      <circle cx="6" cy="12" r="1.4" fill="currentColor" />
      <circle cx="12" cy="12" r="1.4" fill="currentColor" />
      <circle cx="18" cy="12" r="1.4" fill="currentColor" />
    </svg>
  );
}

export function ChevronIcon({ size, className }: IconProps) {
  return (
    <svg {...svgProps({ size, className })}>
      <path d="m8 10 4 4 4-4" />
    </svg>
  );
}

export function ChevronRightIcon({ size, className }: IconProps) {
  return (
    <svg {...svgProps({ size, className })}>
      <path d="m9.5 5 7 7-7 7" />
    </svg>
  );
}

export function CloseIcon({ size, className }: IconProps) {
  return (
    <svg {...svgProps({ size, className })}>
      <path d="m7 7 10 10M17 7 7 17" />
    </svg>
  );
}

export function TextIcon({ size, className }: IconProps) {
  return (
    <svg {...svgProps({ size, className })}>
      <path d="M5 6h14M5 11h14M5 16h9" />
    </svg>
  );
}

export function AudioIcon({ size, className }: IconProps) {
  return (
    <svg {...svgProps({ size, className })}>
      <path d="M10 18.5V6.5l9-1.5v11" />
      <circle cx="8" cy="18.5" r="2.2" />
      <circle cx="17" cy="16" r="2.2" />
    </svg>
  );
}

export function VideoIcon({ size, className }: IconProps) {
  return (
    <svg {...svgProps({ size, className })}>
      <rect x="3.5" y="6" width="12" height="12" rx="2" />
      <path d="m15.5 11 5-3v8l-5-3z" />
    </svg>
  );
}

export function PhotoIcon({ size, className }: IconProps) {
  return (
    <svg {...svgProps({ size, className })}>
      <rect x="3.5" y="5" width="17" height="14" rx="2" />
      <circle cx="9" cy="10" r="1.6" />
      <path d="m4.5 17 4.5-4 3 2.6L15 12.5l4.5 4.5" />
    </svg>
  );
}

export function AlertIcon({ size, className }: IconProps) {
  return (
    <svg {...svgProps({ size, className })}>
      <circle cx="12" cy="12" r="9" />
      <path d="M12 7.5v5.5M12 16.2v.4" />
    </svg>
  );
}

export function SparkIcon({ size, className }: IconProps) {
  return (
    <svg {...svgProps({ size, className })}>
      <path d="M12 4.5 13.6 9l4.5 1.6L13.6 12 12 16.5 10.4 12 6 10.6 10.4 9z" />
      <path d="M18.5 15.5 19.2 17.6l2 .7-2 .7-.7 2.1-.7-2.1-2-.7 2-.7z" opacity="0.7" />
    </svg>
  );
}

export function KeyboardIcon({ size, className }: IconProps) {
  return (
    <svg {...svgProps({ size, className })}>
      <rect x="2.5" y="6.5" width="19" height="11" rx="2" />
      <path d="M6.5 10h.01M10 10h.01M13.5 10h.01M17 10h.01M8 14h8" />
    </svg>
  );
}