import type { SVGProps } from 'react';

const base = (p: SVGProps<SVGSVGElement>) => ({
  width: 18,
  height: 18,
  viewBox: '0 0 24 24',
  fill: 'currentColor',
  'aria-hidden': true as const,
  ...p,
});

export const PlayIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)}><path d="M8 5.5v13a1 1 0 0 0 1.52.85l10.4-6.5a1 1 0 0 0 0-1.7L9.52 4.65A1 1 0 0 0 8 5.5Z" /></svg>
);
export const PauseIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)}><rect x="6.5" y="5" width="4" height="14" rx="1.2" /><rect x="13.5" y="5" width="4" height="14" rx="1.2" /></svg>
);
export const NextIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)}><path d="M6 6.4v11.2a.9.9 0 0 0 1.4.75l8.2-5.6a.9.9 0 0 0 0-1.5L7.4 5.65A.9.9 0 0 0 6 6.4Z" /><rect x="16.5" y="5.5" width="2.6" height="13" rx="1.1" /></svg>
);
export const PrevIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)}><path d="M18 6.4v11.2a.9.9 0 0 1-1.4.75l-8.2-5.6a.9.9 0 0 1 0-1.5l8.2-5.6A.9.9 0 0 1 18 6.4Z" /><rect x="4.9" y="5.5" width="2.6" height="13" rx="1.1" /></svg>
);
export const MusicIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)}><path d="M16 3.5v10.1A3.4 3.4 0 1 0 17.8 16.6V8h2.7V3.5H16Z" /></svg>
);
export const LyricsIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)} fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round"><path d="M4 7h16M4 12h11M4 17h14" /></svg>
);
export const SparkIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)}><path d="M12 2.5c.5 4.6 2.4 7 7 7.5-4.6.5-6.5 2.9-7 7.5-.5-4.6-2.4-7-7-7.5 4.600-.500 6.500-2.900 7-7.500Zm7 12.5c.2 1.900 1 2.800 2.800 3-1.800.2-2.600 1.100-2.800 3-.2-1.900-1-2.800-2.800-3 1.800-.2 2.600-1.100 2.800-3Z" /></svg>
);
export const GearIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)} fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
    <circle cx="12" cy="12" r="3.2" />
    <path d="M12 2.8v2.4M12 18.8v2.4M2.8 12h2.4M18.8 12h2.4M5.5 5.5l1.7 1.7M16.8 16.8l1.7 1.7M5.5 18.5l1.7-1.7M16.8 7.2l1.7-1.7" />
  </svg>
);
export const PinIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)}><path d="M15.2 3.5 20.5 8.8l-1.4 1.4-1.2-.3-3.300 3.300.5 4-1.400 1.400-3.300-3.300-5 5-1.100-1.100 5-5-3.300-3.300 1.400-1.400 4 .5 3.300-3.300-.3-1.200 1.400-1.400Z" /></svg>
);
export const PowerIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)} fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round"><path d="M12 3v8M6.6 6.8a8 8 0 1 0 10.800 0" /></svg>
);
export const SendIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)}><path d="M3.4 20.4 21 12 3.400 3.600l-.1 6.500L15 12 3.300 13.900l.1 6.500Z" /></svg>
);
export const PlusIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)}><path d="M12 5v14M5 12h14" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" /></svg>
);
export const ClockIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)}><circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" strokeWidth="1.8" /><path d="M12 7.500V12l3 2" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" /></svg>
);
export const StopIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)}><rect x="6.500" y="6.500" width="11" height="11" rx="2.5" /></svg>
);
export const TrashIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)}><path d="M5 7h14M10 7V5h4v2M7 7l.8 12h8.400L17 7M10.500 11v5M13.5 11v5" fill="none" stroke="currentColor" strokeWidth="1.700" strokeLinecap="round" strokeLinejoin="round" /></svg>
);
export const BellIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)} fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round"><path d="M6 16.5V11a6 6 0 0 1 12 0v5.5l1.5 1.5h-15L6 16.5ZM10 20.5a2 2 0 0 0 4 0" /></svg>
);
export const ClipboardIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)} fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round"><rect x="6" y="5" width="12" height="16" rx="2" /><path d="M9 5V4a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v1M9.5 11h5M9.5 15h5" /></svg>
);
export const CloseIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)} fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round"><path d="M6 6l12 12M18 6 6 18" /></svg>
);
export const CameraIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)} fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round"><path d="M4 8.5A1.500 1.500 0 0 1 5.500 7H8l1.200-2h5.600L16 7h2.5A1.500 1.500 0 0 1 20 8.5v9a1.500 1.500 0 0 1-1.500 1.500h-13A1.500 1.500 0 0 1 4 17.500v-9Z" /><circle cx="12" cy="13" r="3.200" /></svg>
);

/** Speaker with 0-3 sound waves, or a cross when muted. */
export const VolumeIcon = ({ level, ...p }: SVGProps<SVGSVGElement> & { level: 'muted' | 'low' | 'medium' | 'high' }) => (
  <svg {...base(p)}>
    <path d="M4 9.5v5h3.2l4.3 3.6a.8.8 0 0 0 1.3-.6V6.5a.8.8 0 0 0-1.3-.6L7.2 9.5H4Z" />
    {level === 'muted' && <path d="m16 9.5 4.5 5m0-5-4.5 5" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" />}
    {level !== 'muted' && <path d="M15.5 9.4a3.6 3.6 0 0 1 0 5.2" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" />}
    {(level === 'medium' || level === 'high') && <path d="M17.9 7.3a6.8 6.8 0 0 1 0 9.4" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" />}
    {level === 'high' && <path d="M20.2 5.2a9.8 9.8 0 0 1 0 13.6" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" />}
  </svg>
);

const stroke = (p: SVGProps<SVGSVGElement>) => ({ ...base(p), fill: 'none', stroke: 'currentColor', strokeWidth: 2, strokeLinecap: 'round' as const, strokeLinejoin: 'round' as const });
export const ArrowUpIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...stroke(p)}><path d="M12 19V5M6 11l6-6 6 6" /></svg>
);
export const ArrowDownIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...stroke(p)}><path d="M12 5v14M6 13l6 6 6-6" /></svg>
);
export const CheckIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...stroke(p)}><path d="M5 12.5l4.5 4.5L19 7.5" /></svg>
);
export const CrossIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...stroke(p)}><path d="M6 6l12 12M18 6L6 18" /></svg>
);
export const NoEntryIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...stroke(p)}><circle cx="12" cy="12" r="8" /><path d="M8.5 12h7" /></svg>
);
export const TransferIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...stroke(p)}><path d="M8 4v14M4 8l4-4 4 4M16 20V6M12 16l4 4 4-4" /></svg>
);
export const FolderIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...stroke(p)}><path d="M3.5 7.5a2 2 0 0 1 2-2H9l2 2.2h7.5a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2V7.5Z" /></svg>
);
export const MoreIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)}><circle cx="5.5" cy="12" r="1.7" /><circle cx="12" cy="12" r="1.7" /><circle cx="18.5" cy="12" r="1.7" /></svg>
);
const line = { fill: 'none', stroke: 'currentColor', strokeWidth: 1.8, strokeLinecap: 'round', strokeLinejoin: 'round' } as const;
export const PaletteIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)} {...line}><path d="M12 3a9 9 0 1 0 0 18c1.2 0 1.8-.8 1.8-1.7 0-1.3-1.1-1.6-1.1-2.8 0-1 .8-1.7 1.9-1.7H17a4 4 0 0 0 4-4C21 6.5 17 3 12 3Z" /><circle cx="7.5" cy="11" r="1" /><circle cx="10" cy="7" r="1" /><circle cx="14.5" cy="7" r="1" /></svg>
);
export const IslandIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)} {...line}><rect x="3" y="4" width="18" height="16" rx="3" /><rect x="8" y="6.5" width="8" height="3" rx="1.5" /></svg>
);
export const RepeatIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)} {...line}><path d="M20 12a8 8 0 1 1-2.6-5.9M20 3.5V8h-4.5" /></svg>
);
export const SearchIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)} {...line}><circle cx="11" cy="11" r="6.5" /><path d="m20 20-4.2-4.2" /></svg>
);
/** VEX Lens: a frame around what is being looked at. */
export const LensIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)} {...line}><path d="M4 8.5V6a2 2 0 0 1 2-2h2.5M15.5 4H18a2 2 0 0 1 2 2v2.5M20 15.5V18a2 2 0 0 1-2 2h-2.5M8.5 20H6a2 2 0 0 1-2-2v-2.5" /><circle cx="12" cy="12" r="3.5" /></svg>
);
export const PhoneIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)} {...line}><rect x="6.5" y="2.5" width="11" height="19" rx="2.5" /><path d="M10.5 18.5h3" /></svg>
);
export const CodeIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)} {...line}><path d="m8.5 7-5 5 5 5M15.5 7l5 5-5 5" /></svg>
);
export const InfoIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)} {...line}><circle cx="12" cy="12" r="9" /><path d="M12 11v5.5M12 7.6v.1" /></svg>
);
export const ArchiveIcon = (p: SVGProps<SVGSVGElement>) => (
  <svg {...base(p)} {...line}><rect x="3.5" y="4.5" width="17" height="4.5" rx="1.2" /><path d="M5 9v9a1.5 1.5 0 0 0 1.5 1.5h11A1.5 1.5 0 0 0 19 18V9M10 13h4" /></svg>
);
