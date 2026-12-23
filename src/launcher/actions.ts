import type { LauncherFilter, LauncherRow, Settings } from '../shared/types';

export type ActionId = 'run' | 'look' | 'lens' | 'reveal' | 'admin' | 'pin' | 'copyPath' | 'copyName' | 'copySum' | 'note' | 'explain' | 'summarize' | 'translate' | 'web' | 'forget';
export interface RowAction {
  id: ActionId;
  label: string;
  /** The keys that do this without opening the menu. */
  keys?: string;
}

/** What Enter does on a row, shown on the selected row and in the footer. */
export function enterLabel(row: LauncherRow): string {
  switch (row.category) {
    case 'app':
    case 'file':
    case 'folder':
    case 'setting':
      return 'Open';
    case 'ai':
      return 'Ask';
    case 'web':
      return 'Search';
    case 'clip':
      return 'Copy';
    default:
  }
  const a = row.target.type === 'command' ? row.target.action : null;
  if (a?.type === 'calc' || a?.type === 'time' || a?.type === 'date') return 'Copy';
  if (a?.type === 'fill') return row.section === 'Recent searches' ? 'Search again' : 'Use';
  if (a?.type === 'openFolder' || a?.type === 'openVexSettings' || a?.type === 'openWindowsSettings') return 'Open';
  if (a?.type === 'control' && /^(open|vexPage|showIsland)/.test(a.what.do)) return 'Open';
  return 'Run';
}

const MAX_WEB = 300;

export interface ActionOptions {
  web: boolean;
  /** The provider that answers questions about copied text; null when that is off or not set up. */
  ai: string | null;
  /** What "Translate" translates to. */
  language: string;
}

/** Everything that can be done with a row, the Enter action first and what cannot be undone last. */
export function rowActions(row: LauncherRow, o: ActionOptions): RowAction[] {
  const out: RowAction[] = row.available ? [{ id: 'run', label: enterLabel(row), keys: '↵' }] : [];
  const files = row.category === 'file' || row.category === 'folder';
  const clipImage = row.category === 'clip' && row.subtitle === 'Copied image';
  const action = row.target.type === 'command' ? row.target.action : null;
  if (row.available && (clipImage || (row.category === 'file' && row.fileKind === 'image'))) out.push({ id: 'lens', label: 'Look at it with Lens' });
  if (row.available && (files || row.category === 'clip')) out.push({ id: 'look', label: 'Large preview', keys: 'Ctrl Space' });
  if (files) out.push({ id: 'reveal', label: 'Show in folder', keys: '⇧↵' }, { id: 'copyPath', label: 'Copy path', keys: 'Ctrl ⇧ C' }, { id: 'copyName', label: 'Copy name' });
  if (row.category === 'app') {
    out.push({ id: 'pin', label: row.pinned ? 'Unpin' : 'Pin to the start', keys: 'Ctrl P' });
    if (row.available && row.appKind === 'desktop') out.push({ id: 'admin', label: 'Run as administrator' });
    out.push({ id: 'copyName', label: 'Copy name' });
  }
  if (row.available && action?.type === 'calc') out.push({ id: 'copySum', label: 'Copy with the calculation' }, { id: 'note', label: 'Add to notes' });
  if (row.category === 'clip' && !clipImage) {
    out.push({ id: 'note', label: 'Add to notes' });
    if (o.ai) out.push({ id: 'explain', label: `Explain with ${o.ai}` }, { id: 'summarize', label: `Summarise with ${o.ai}` }, { id: 'translate', label: `Translate to ${o.language} with ${o.ai}` });
  }
  if (o.web && !clipImage && (row.category === 'clip' || row.category === 'app' || row.category === 'file') && row.title.length <= MAX_WEB) out.push({ id: 'web', label: 'Search the web for this' });
  if (row.category === 'clip') out.push({ id: 'forget', label: 'Remove from the clipboard history' });
  return out;
}

/** The filters whose sources are switched on, in the order Tab goes through them. */
export function filters(l: Settings['launcher']): Array<{ id: LauncherFilter; label: string }> {
  const all: Array<[LauncherFilter, string, boolean]> = [
    ['all', 'All', true],
    ['apps', 'Apps', l.apps],
    ['files', 'Files', l.files],
    ['clipboard', 'Clipboard', l.clipboard],
    ['actions', 'Actions', l.commands],
    ['settings', 'Settings', l.commands || l.windowsSettings],
  ];
  return all.filter((f) => f[2]).map(([id, label]) => ({ id, label }));
}
