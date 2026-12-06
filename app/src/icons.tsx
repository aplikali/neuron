const PATHS = {
  keypad: (
    <>
      <rect x="3" y="3" width="14" height="14" rx="3.2" />
      <path d="M7 7h.01M10 7h.01M13 7h.01M7 10h.01M10 10h.01M13 10h.01M7 13h.01M10 13h.01" />
    </>
  ),
  mouse: (
    <>
      <rect x="5.5" y="2.5" width="9" height="15" rx="4.5" />
      <path d="M10 2.5v5" />
    </>
  ),
  split: (
    <>
      <path d="M2 6.5A1.5 1.5 0 0 1 3.5 5h4A1.5 1.5 0 0 1 9 6.5V13l-2 2H3.5A1.5 1.5 0 0 1 2 13.5z" />
      <path d="M18 6.5A1.5 1.5 0 0 0 16.5 5h-4A1.5 1.5 0 0 0 11 6.5V13l2 2h3.5a1.5 1.5 0 0 0 1.5-1.5z" />
    </>
  ),
  devices: (
    <>
      <rect x="2" y="5" width="10" height="10" rx="2.2" />
      <rect x="13.5" y="3.5" width="4.5" height="8" rx="2.25" />
    </>
  ),
  check: <path d="m4.5 10.5 3.6 3.6 7.4-8.2" />,
  chevron: <path d="m7.5 4.5 5.5 5.5-5.5 5.5" />,
  bolt: <path d="M11 1.5 4 11h5.5l-1 7.5L16 9h-5.5z" fill="currentColor" stroke="none" />,
  chevronDown: <path d="m6 8 4 4 4-4" />,
  keys: (
    <>
      <rect x="2" y="5" width="16" height="10" rx="2.2" />
      <path d="M5.5 8.4h.01M8.5 8.4h.01M11.5 8.4h.01M14.5 8.4h.01M6.5 11.8h7" />
    </>
  ),
  layers: (
    <>
      <path d="M10 3 2.8 6.8 10 10.6l7.2-3.8z" />
      <path d="m2.8 10.6 7.2 3.8 7.2-3.8" />
      <path d="m2.8 14.2 7.2 3.8 7.2-3.8" opacity=".5" />
    </>
  ),
  off: (
    <>
      <circle cx="10" cy="10" r="7" />
      <path d="m5.1 5.1 9.8 9.8" />
    </>
  ),
  inherit: <path d="M10 3v9.5M6 8.8l4 4 4-4M4.5 16.5h11" />,
  text: <path d="M4.5 5.5V4h11v1.5M10 4v12M7.5 16h5" />,
  script: (
    <path d="M7 4.5c-1.6 0-2.2.8-2.2 2.2v1.6c0 .9-.5 1.5-1.3 1.7.8.2 1.3.8 1.3 1.7v1.6c0 1.4.6 2.2 2.2 2.2M13 4.5c1.6 0 2.2.8 2.2 2.2v1.6c0 .9.5 1.5 1.3 1.7-.8.2-1.3.8-1.3 1.7v1.6c0 1.4-.6 2.2-2.2 2.2" />
  ),
  power: (
    <>
      <path d="M10 2.8v6.4" />
      <path d="M6.1 5.3a6.2 6.2 0 1 0 7.8 0" />
    </>
  ),
  search: (
    <>
      <circle cx="9" cy="9" r="5.5" />
      <path d="m13.2 13.2 3.3 3.3" />
    </>
  ),
  x: <path d="m5.5 5.5 9 9M14.5 5.5l-9 9" />,
  sliders: (
    <>
      <path d="M3.5 6h8M15.5 6h1M3.5 14h2M9.5 14h7" />
      <circle cx="13.5" cy="6" r="2" />
      <circle cx="7.5" cy="14" r="2" />
    </>
  ),
  plus: <path d="M10 4.5v11M4.5 10h11" />,
};

export type IconName = keyof typeof PATHS;

export function Icon({ name, className = "" }: { name: IconName; className?: string }) {
  return (
    <svg className={`ic ${className}`} viewBox="0 0 20 20">
      {PATHS[name]}
    </svg>
  );
}

export function Logo() {
  return (
    <svg className="logo" viewBox="0 0 28 28">
      <rect x=".5" y=".5" width="27" height="27" rx="8" fill="#202126" stroke="rgba(255,255,255,.1)" />
      <path d="M8.5 19 14 9.5 19.5 19M8.5 19h11" fill="none" stroke="#9aa0b0" strokeWidth="1.5" strokeLinecap="round" />
      <g fill="#e8eaf0">
        <circle cx="14" cy="9.5" r="2.4" />
        <circle cx="8.5" cy="19" r="2.4" />
        <circle cx="19.5" cy="19" r="2.4" />
      </g>
    </svg>
  );
}
