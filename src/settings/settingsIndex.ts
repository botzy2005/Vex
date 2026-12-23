import type { Page } from './pages';

/** Every setting that can be looked for, by the page it is on. `tests/settings_shell_ui_test.py` compares this with
 *  the rows the pages really show, so a new or renamed setting cannot be forgotten here. */
const BY_PAGE: Record<Page, string[]> = {
  appearance: ['Theme|dark light mode', 'Shape|pill notch', 'Glass opacity|transparency', 'Corner radius|round', 'Size|scale bigger smaller', 'Window background|mica solid', 'Accent colour|artwork color', 'Custom accent|color', 'Animation|motion reduce'],
  island: ['Display|monitor screen', 'Position|move left right', 'Gap from top edge|margin', 'Show the island|visibility auto-hide hide always', 'Hide delay|auto-hide', 'Expand on hover|open', 'Hover delay', 'Collapse delay|close', 'Global shortcut|hotkey keyboard', 'Show timers on the island|pomodoro countdown', 'Volume button|sound', 'Volume step|sound'],
  music: ['Show album artwork|cover', 'Show equalizer|bars', 'Show lyrics', 'Lyrics in the collapsed island', 'Lyrics highlight|karaoke sweep glow line', 'Word-by-word highlighting|karaoke', 'Lyrics font', 'Lyrics size', 'Lyrics animation speed', 'Lyrics timing offset|sync delay late early', 'Find lyrics automatically|lrclib online'],
  assistant: ['Preview the assistant face', 'Provider|ai openai gemini claude ollama openrouter', 'Ollama address|server', 'Server address|openai compatible base url', 'API key|secret credential', 'Let the model think first|reasoning', 'Keep model loaded|memory', 'Context window|tokens', 'Connection|test', 'Model|ai', 'System prompt|instructions', 'Share music only when I ask|privacy context', 'Chat history|delete chats'],
  notifications: ['Show Windows notifications in the island|toast', 'Show previews|privacy', 'Group by app', 'History size', 'History|clear'],
  clipboard: ['Keep a clipboard history|copy paste', 'Pause recording', 'History size', 'Include images|pictures', 'Skip things that look private|password', 'Keep history after VEX restarts', 'AI actions on an entry', 'Clear history|delete'],
  screenshot: ['Default format|png jpg', 'Save location|folder', 'Capture shortcut|hotkey keyboard', 'The shortcut captures|region window screen', 'Capture sound', 'Screenshot history', 'Clear history|delete'],
  lens: ['Lens|turn on', 'Copy text, open links, read QR codes|ocr', 'Identify, explain, summarise, translate, answer questions|ai', 'Find the same picture on the web|visual search', 'Search Google Images', 'Shortcut|hotkey keyboard', 'Translate to|language', 'Send to an online AI provider without asking|privacy cloud', 'Model for Lens|ai', 'Find on the web|google cloud vision', 'Google Cloud Vision key|api key'],
  launcher: ['Turn on the launcher|search', 'Shortcut|hotkey keyboard', 'Applications|apps', 'Files and folders', 'Windows settings', 'Clipboard history', 'Actions and commands', 'Web search', 'Search engine|google duckduckgo bing', 'AI commands', 'Show a preview', 'Maximum results', 'Remember recent launches and searches|history', 'Clear history|delete'],
  routines: [],
  connect: ['Turn on VEX Connect|phone android', 'Name shown on your phone', 'Port|network', 'Show file transfers on the island', 'Show the island when a transfer starts or ends', 'Keep the result for', 'Pair and manage phones|android'],
  general: ['Start with Windows|autostart startup boot', 'Introduction|welcome first run setup'],
  data: ['Back up|export save', 'Restore|import', 'Data folder|files location'],
  developer: ['Record playback timing|log', 'Also test with thinking on|ollama speed'],
  about: ['Version'],
};

export interface Setting {
  page: Page;
  label: string;
  words: string;
}

export const SETTINGS: Setting[] = (Object.keys(BY_PAGE) as Page[]).flatMap((page) =>
  BY_PAGE[page].map((s) => {
    const [label, words = ''] = s.split('|');
    return { page, label, words: `${label} ${words}`.toLowerCase() };
  }),
);

/** Settings whose name or synonyms contain every word typed; names that start with it come first. */
export function findSettings(query: string, pageTitle: (p: Page) => string, limit = 12): Setting[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return [];
  const rank = (s: Setting) => (s.label.toLowerCase().startsWith(words[0]) ? 0 : s.label.toLowerCase().includes(words[0]) ? 1 : 2);
  return SETTINGS.filter((s) => {
    const text = `${s.words} ${pageTitle(s.page).toLowerCase()}`;
    return words.every((w) => text.includes(w));
  })
    .map((s, i) => ({ s, i }))
    .sort((a, b) => rank(a.s) - rank(b.s) || a.i - b.i)
    .slice(0, limit)
    .map((x) => x.s);
}
