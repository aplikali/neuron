<linearGradient id="key" x1="0" x2="1" y1=".5" y2=".38">
    <stop stop-color="#23252d" /><stop offset=".24" stop-color="#32343e" /><stop
        offset=".7"
        stop-color="#40434d"
    /><stop offset="1" stop-color="#2c2e37" />
</linearGradient>
<linearGradient id="lip" x1=".2" y1="0" x2=".6" y2="1">
    <stop stop-color="#a1a5b2" /><stop offset=".22" stop-color="#5a5d69" /><stop offset="1" stop-color="#252731" />
</linearGradient>
<rect x="-26" y="-27" width="52" height="50" rx="5" id="square-face" />
<g id="square">
    <rect x="-29" y="-28" width="58" height="58" rx="6" fill="#14151a" stroke="#06070a" stroke-width="2" />
    <use href="#square-face" fill="url(#key)" stroke="url(#lip)" stroke-width="1.6" />
    <path d="M-23 23H23L26 27H-26Z" fill="#21232b" />
</g>
<rect x="-46" y="-27" width="92" height="50" rx="5" id="wide-face" />
<g id="wide">
    <rect x="-50" y="-28" width="100" height="58" rx="6" fill="#14151a" stroke="#06070a" stroke-width="2" />
    <use href="#wide-face" fill="url(#key)" stroke="url(#lip)" stroke-width="1.6" />
    <path d="M-42 23H42L46 27H-46Z" fill="#21232b" />
</g>
<path
    d="M-46 -27H51Q56 -27 56 -22V-12Q56 -9 52 -6L21 20Q17 23 11 23H-46Q-51 23 -51 18V-22Q-51 -27 -46 -27Z"
    id="corner-face"
/>
<g id="corner">
    <path
        d="M-49 -28H55Q60 -28 60 -22V-8Q60 -5 56 -2L23 26Q19 30 12 30H-49Q-55 30 -55 24V-22Q-55 -28 -49 -28Z"
        fill="#14151a"
        stroke="#06070a"
        stroke-width="2"
    />
    <use href="#corner-face" fill="url(#key)" stroke="url(#lip)" stroke-width="1.6" />
</g>
<path d="M-49 -27H50Q56 -27 51 -21L1 19Q-3 23 -10 23H-49Q-54 23 -54 18V-22Q-54 -27 -49 -27Z" id="chamfer-face" />
<g id="chamfer">
    <path
        d="M-52 -28H59Q66 -28 61 -21L5 24Q-2 30 -10 30H-52Q-58 30 -58 24V-22Q-58 -28 -52 -28Z"
        fill="#14151a"
        stroke="#06070a"
        stroke-width="2"
    />
    <use href="#chamfer-face" fill="url(#key)" stroke="url(#lip)" stroke-width="1.6" />
</g>
<rect id="space-face" x="-50" y="-35" width="100" height="62" rx="9" />
<ellipse id="thumb-face" rx="21" ry="15" />
<ellipse id="aux-face" rx="18" ry="11" />
