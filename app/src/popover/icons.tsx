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
};

export function Icon({ name, className = "" }: { name: keyof typeof PATHS; className?: string }) {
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
