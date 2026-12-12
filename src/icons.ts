const svg = (body: string, size = 16) =>
  `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${body}</svg>`;

export const icons = {
  // A half-closed eye: the lazy mark.
  logo: `<svg width="20" height="20" viewBox="0 0 24 24" aria-hidden="true"><path d="M2 8h20c-1.3 5.6-5.1 9-10 9S3.3 13.6 2 8Z" fill="var(--accent)"/></svg>`,
  mouse: svg('<rect x="6" y="3" width="12" height="18" rx="6"/><path d="M12 7v4"/>'),
  keyboard: svg('<rect x="2.5" y="6" width="19" height="12" rx="2.5"/><path d="M6.5 10h.01M10 10h.01M14 10h.01M17.5 10h.01M8 14h8"/>'),
  macro: svg('<path d="M4 6h11M4 12h7M4 18h9"/><circle cx="18" cy="15" r="3.5"/>'),
  settings: svg('<path d="M4 7h9M19 7h1M4 17h1M11 17h9"/><circle cx="16" cy="7" r="2.5"/><circle cx="8" cy="17" r="2.5"/>'),
  plus: svg('<path d="M12 5v14M5 12h14"/>'),
  pencil: svg('<path d="M4 20l1-4L16 5l3 3L8 19l-4 1Z"/>'),
  trash: svg('<path d="M5 7h14M10 7V4h4v3M7 7l1 13h8l1-13"/>'),
  up: svg('<path d="M6 14l6-6 6 6"/>'),
  down: svg('<path d="M6 10l6 6 6-6"/>'),
  x: svg('<path d="M6 6l12 12M18 6L6 18"/>'),
  min: svg('<path d="M6 12h12"/>'),
  max: svg('<rect x="6" y="6" width="12" height="12" rx="1.5"/>'),
  compact: svg('<rect x="3" y="4" width="18" height="16" rx="2"/><rect x="12" y="11" width="6" height="6" rx="1"/>'),
  pin: svg('<path d="M9 4h6l-1 6 3 3H7l3-3-1-6ZM12 13v7"/>'),
  theme: svg('<circle cx="12" cy="12" r="8"/><path d="M12 4v16a8 8 0 0 0 0-16Z" fill="currentColor"/>'),
  target: svg('<circle cx="12" cy="12" r="6"/><path d="M12 2v4M12 18v4M2 12h4M18 12h4"/>'),
  record: svg('<circle cx="12" cy="12" r="6" fill="currentColor"/>'),
  stopSquare: svg('<rect x="7" y="7" width="10" height="10" rx="1.5" fill="currentColor"/>'),
};
