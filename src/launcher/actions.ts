import type { LauncherFilter, LauncherRow, Settings } from '../shared/types';

export type ActionId = 'run' | 'reveal' | 'pin' | 'copyPath' | 'copyName' | 'web';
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

/** Everything that can be done with a row, the Enter action first. */
export function rowActions(row: LauncherRow, web: boolean): RowAction[] {
  const out: RowAction[] = row.available ? [{ id: 'run', label: enterLabel(row), keys: '↵' }] : [];
  if (row.category === 'file' || row.category === 'folder') {
    out.push({ id: 'reveal', label: 'Show in folder', keys: '⇧↵' }, { id: 'copyPath', label: 'Copy path', keys: 'Ctrl ⇧ C' }, { id: 'copyName', label: 'Copy name' });
  }
  if (row.category === 'app') out.push({ id: 'pin', label: row.pinned ? 'Unpin' : 'Pin to the start', keys: 'Ctrl P' }, { id: 'copyName', label: 'Copy name' });
  const isImage = row.category === 'clip' && row.subtitle === 'Copied image';
  if (web && !isImage && (row.category === 'clip' || row.category === 'app' || row.category === 'file') && row.title.length <= MAX_WEB) out.push({ id: 'web', label: 'Search the web for this' });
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
