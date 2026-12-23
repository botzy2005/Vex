import type { SVGProps } from 'react';

const base = (p: SVGProps<SVGSVGElement>) => ({
  width: 16, height: 16, viewBox: '0 0 24 24', fill: 'none', stroke: 'currentColor', strokeWidth: 1.8,
  strokeLinecap: 'round' as const, strokeLinejoin: 'round' as const, 'aria-hidden': true, ...p,
});

export const TranslateIcon = (p: SVGProps<SVGSVGElement>) => <svg {...base(p)}><path d="M4 6h10M9 4v2M12 6c-1 4-4 7-8 9M6.5 9.5c1 2.5 3 4.2 5.5 5.5M12.5 20l4-9.5 4 9.5M14 17h5" /></svg>;
export const NoteIcon = (p: SVGProps<SVGSVGElement>) => <svg {...base(p)}><path d="M14 4H6a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h7l7-7V6a2 2 0 0 0-2-2M20 13h-5a2 2 0 0 0-2 2v5" /></svg>;
export const QrIcon = (p: SVGProps<SVGSVGElement>) => <svg {...base(p)}><path d="M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h2v2M20 14v2M14 20h2M20 20h-1" /></svg>;
export const GlobeIcon = (p: SVGProps<SVGSVGElement>) => <svg {...base(p)}><circle cx="12" cy="12" r="8.5" /><path d="M3.5 12h17M12 3.5c3 3 3 14 0 17M12 3.5c-3 3-3 14 0 17" /></svg>;
export const AgainIcon = (p: SVGProps<SVGSVGElement>) => <svg {...base(p)}><path d="M19.5 12a7.5 7.5 0 1 1-2.2-5.3L19.5 9M19.5 4.5V9H15" /></svg>;
export const ListIcon = (p: SVGProps<SVGSVGElement>) => <svg {...base(p)}><path d="M5 7h14M5 12h14M5 17h8" /></svg>;
export const ChevronIcon = (p: SVGProps<SVGSVGElement>) => <svg {...base(p)}><path d="m7 10 5 5 5-5" /></svg>;
export const BackIcon = (p: SVGProps<SVGSVGElement>) => <svg {...base(p)}><path d="M4 9V6a2 2 0 0 1 2-2h3M15 4h3a2 2 0 0 1 2 2v3M20 15v3a2 2 0 0 1-2 2h-3M9 20H6a2 2 0 0 1-2-2v-3" /></svg>;
