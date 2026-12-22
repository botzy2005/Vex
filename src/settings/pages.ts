import type { JSX, SVGProps } from 'react';
import { ArchiveIcon, BellIcon, CameraIcon, ClipboardIcon, CodeIcon, InfoIcon, IslandIcon, LensIcon, MusicIcon, PaletteIcon, PhoneIcon, PlayIcon, PowerIcon, SearchIcon, SparkIcon } from '../island/icons';

export type Page = 'appearance' | 'island' | 'music' | 'assistant' | 'notifications' | 'clipboard' | 'screenshot' | 'lens' | 'launcher' | 'routines' | 'connect' | 'general' | 'data' | 'developer' | 'about';
export type PageMeta = { id: Page; label: string; title: string; desc: string; icon: (p: SVGProps<SVGSVGElement>) => JSX.Element };

/** The sidebar, in three groups. Each page gets one title and a one-line description in its header. */
export const GROUPS: Array<{ label: string; pages: PageMeta[] }> = [
  {
    label: 'Island',
    pages: [
      { id: 'appearance', label: 'Appearance', title: 'Appearance', desc: 'Theme, accent colour, shape and motion of the island and VEX windows.', icon: PaletteIcon },
      { id: 'island', label: 'Island', title: 'Island', desc: 'Where the island sits, when it hides, and how it opens.', icon: IslandIcon },
      { id: 'music', label: 'Music & lyrics', title: 'Music & lyrics', desc: 'What the island shows while something plays, and how lyrics are found and highlighted.', icon: MusicIcon },
    ],
  },
  {
    label: 'Features',
    pages: [
      { id: 'assistant', label: 'Assistant', title: 'Assistant', desc: 'The AI provider and model the assistant uses, and what it may see.', icon: SparkIcon },
      { id: 'notifications', label: 'Notifications', title: 'Notifications', desc: 'Windows notifications on the island.', icon: BellIcon },
      { id: 'clipboard', label: 'Clipboard', title: 'Clipboard', desc: 'History of what you copy, kept only on this PC.', icon: ClipboardIcon },
      { id: 'screenshot', label: 'Screenshot', title: 'Screenshot', desc: 'Capture shortcut, where captures are saved, and what happens after.', icon: CameraIcon },
      { id: 'lens', label: 'Lens', title: 'Lens', desc: 'Read, translate, identify and ask about a part of the screen.', icon: LensIcon },
      { id: 'launcher', label: 'Launcher', title: 'Launcher', desc: 'The quick launcher: its shortcut and what it searches.', icon: SearchIcon },
      { id: 'routines', label: 'Routines', title: 'Routines', desc: 'Open everything for a task at once, or let VEX do something when something happens.', icon: PlayIcon },
      { id: 'connect', label: 'Phone', title: 'Phone (VEX Connect)', desc: 'Send files between this PC and your phone over your local network.', icon: PhoneIcon },
    ],
  },
  {
    label: 'System',
    pages: [
      { id: 'general', label: 'General', title: 'General', desc: 'How VEX starts.', icon: PowerIcon },
      { id: 'data', label: 'Data & backup', title: 'Data & backup', desc: 'Take your settings, notes and routines with you, and see where everything is kept.', icon: ArchiveIcon },
      { id: 'developer', label: 'Developer', title: 'Developer', desc: 'Measurements and logs for checking how VEX performs on this PC.', icon: CodeIcon },
      { id: 'about', label: 'About', title: 'About VEX', desc: 'Version, privacy and project information.', icon: InfoIcon },
    ],
  },
];
export const PAGES = GROUPS.flatMap((g) => g.pages);
export const asPage = (id: string | null): Page | undefined => PAGES.find((p) => p.id === id)?.id;
