// One small stroke glyph per skill, drawn for this project (not game art).
const svg = (body) =>
  `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">${body}</svg>`;

export const skillIcons = {
  Attack: svg('<path d="M20 4h-4.5L8 11.5l4.5 4.5L20 8.5z"/><path d="m5.5 13 5.5 5.5M8.2 15.8 4 20"/>'),
  Strength: svg('<path d="M7 7.5v9M17 7.5v9M4 10v4M20 10v4M7 12h10"/>'),
  Defence: svg('<path d="M12 3 5 6v5c0 4.5 3 8.3 7 10 4-1.7 7-5.5 7-10V6z"/><path d="M12 7v10"/>'),
  Ranged: svg('<path d="M8 3a13 13 0 0 1 0 18"/><path d="M8 3v18"/><path d="M3.5 12H19"/><path d="m16 9 3 3-3 3"/><path d="M3.5 12 2 10.5M3.5 12 2 13.5"/>'),
  Prayer: svg('<path d="M12 3v3.5M12 17.5V21M3 12h3.5M17.5 12H21M5.6 5.6l2.5 2.5M15.9 15.9l2.5 2.5M5.6 18.4l2.5-2.5M15.9 8.1l2.5-2.5"/><circle cx="12" cy="12" r="2.6"/>'),
  Magic: svg('<path d="M4 20 14.5 9.5"/><path d="M17 3v4M15 5h4M19.5 10v3M18 11.5h3M10 3.5v2.5M8.75 4.75h2.5"/>'),
  Hitpoints: svg('<path d="M12 20s-7.5-4.6-7.5-10.2A4.2 4.2 0 0 1 12 7.3a4.2 4.2 0 0 1 7.5 2.5C19.5 15.4 12 20 12 20z"/>'),
  Mining: svg('<g transform="rotate(-38 12 12)"><path d="M3.5 9Q12 2 20.5 9Q12 5.8 3.5 9z"/><path d="M12 6v15.5"/></g>'),
  Fishing: svg('<path d="M3 12c3-4.2 8.5-5.2 12.5-2.3L20.5 7v10l-5-2.7C11.5 17.2 6 16.2 3 12z"/><circle cx="7.6" cy="11.4" r=".5" fill="currentColor"/>'),
  Woodcutting: svg('<path d="M12 3 6.5 10.5h3L5.5 16.5h13l-4-6h3z"/><path d="M12 16.5V21"/>'),
  Farming: svg('<path d="M12 21v-9"/><path d="M12 12c0-4.2 3-6.5 7.5-6.5 0 4.2-3 6.5-7.5 6.5z"/><path d="M12 14.5c0-3.3-2.4-5.5-6.5-5.5 0 3.3 2.4 5.5 6.5 5.5z"/>'),
  Hunter: svg('<circle cx="6.5" cy="10.5" r="1.7"/><circle cx="10" cy="6.5" r="1.7"/><circle cx="14.5" cy="6.5" r="1.7"/><circle cx="18" cy="10.5" r="1.7"/><path d="M12.2 11.5c-2.8 0-5.2 3.2-5.2 5.6 0 1.8 1.3 2.9 2.8 2.9.9 0 1.5-.6 2.4-.6s1.5.6 2.4.6c1.5 0 2.8-1.1 2.8-2.9 0-2.4-2.4-5.6-5.2-5.6z"/>'),
  Smithing: svg('<path d="M3.5 8h11c0 2.3 2 3.8 5 3.8v.7c-2.6.3-4.2 1.5-4.5 3.5H8.5c-.4-2.6-2.4-4.6-5-5z"/><path d="M8 20h9M10 16v4M15 16v4"/>'),
  Herblore: svg('<path d="M9.5 3h5M10.2 3v5.8L5.3 17.6A2.3 2.3 0 0 0 7.3 21h9.4a2.3 2.3 0 0 0 2-3.4l-4.9-8.8V3"/><path d="M7.4 14.5h9.2"/>'),
  Cooking: svg('<path d="M4.5 11h15v3.5a5.5 5.5 0 0 1-5.5 5.5h-4a5.5 5.5 0 0 1-5.5-5.5z"/><path d="M2.5 11h2M19.5 11h2"/><path d="M9.5 3.5c-1 1.4.9 2.2 0 3.8M14.5 3.5c-1 1.4.9 2.2 0 3.8"/>'),
  Crafting: svg('<path d="M7 4h10l3.5 5L12 20.5 3.5 9z"/><path d="M3.5 9h17M9.5 4 8 9l4 11.5L16 9l-1.5-5"/>'),
  Firemaking: svg('<path d="M12 21c-3.9 0-6.5-2.7-6.5-6.2 0-4.3 3.7-6.1 4.2-10.8 2.6 1.6 4.3 4.3 4.3 7 1-.7 1.6-1.8 1.8-3.2 1.6 1.6 2.7 4.4 2.7 7 0 3.5-2.6 6.2-6.5 6.2z"/><path d="M12 21c-1.6 0-2.7-1.1-2.7-2.6 0-1.8 1.6-2.6 2.2-4.4 1.6 1.1 3.2 2.5 3.2 4.4 0 1.5-1.1 2.6-2.7 2.6z"/>'),
  Fletching: svg('<path d="M20 4C12.5 4 6.5 9 6.5 16v1.5"/><path d="M20 4c0 7.5-5 13.5-12.3 13.5"/><path d="M4 20l9.5-9.5"/>'),
  Runecraft: svg('<path d="M12 3 20 12l-8 9-8-9z"/><path d="M12 7.5v9M9.2 10.3 12 7.5l2.8 2.8"/>'),
  Construction: svg('<rect x="3.5" y="5" width="17" height="14" rx="1.5"/><path d="M3.5 9.7h17M3.5 14.3h17M9 5v4.7M15 5v4.7M12 9.7v4.6M7 14.3V19M17 14.3V19"/>'),
  Agility: svg('<path d="M13.5 3 5.5 13.5h6l-1 7.5 8-10.5h-6z"/>'),
  Thieving: svg('<path d="M3 9.5c3-1.6 6-1.6 9 0 3-1.6 6-1.6 9 0v1.8c0 3-2.4 5-5 5-2 0-3.2-1.5-4-3-.8 1.5-2 3-4 3-2.6 0-5-2-5-5z"/><path d="M6.8 11.8h2.4M14.8 11.8h2.4"/>'),
  Slayer: svg('<path d="M12 3a7.5 7.5 0 0 0-7.5 7.5c0 2.8 1.5 4.7 3.5 5.6V20h8v-3.9c2-.9 3.5-2.8 3.5-5.6A7.5 7.5 0 0 0 12 3z"/><circle cx="9" cy="11" r="1.5"/><circle cx="15" cy="11" r="1.5"/><path d="M11 20v-2.2M13 20v-2.2"/>'),
  Sailing: svg('<circle cx="12" cy="5.2" r="2"/><path d="M12 7.2V21M8.5 10.5h7"/><path d="M4.5 13.5a7.5 7.5 0 0 0 15 0"/><path d="m3 15 1.5-1.5L6 15M18 15l1.5-1.5L21 15"/>'),
};

export const skillIcon = (name) => skillIcons[name] ?? svg('<circle cx="12" cy="12" r="7"/>');
