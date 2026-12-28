// The tabs of the sidebar on the right of the main window, in this order.
// A new one needs an entry here, a command with the same name, and its component in Sidebar.svelte.
import type { IconName } from '../components/Icon.svelte';

export const PANELS = [
  { id: 'effects', icon: 'effects' },
  { id: 'keys', icon: 'keys' },
] as const satisfies { id: string; icon: IconName }[];

export type PanelId = (typeof PANELS)[number]['id'];
export const PANEL_IDS: readonly PanelId[] = PANELS.map((p) => p.id);
