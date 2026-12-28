const NAMES: Record<string, string> = {
  ' ': 'Space', ArrowUp: 'Up', ArrowDown: 'Down', ArrowLeft: 'Left', ArrowRight: 'Right', Delete: 'Del', Escape: 'Esc',
};

type Press = Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'shiftKey'>;

/** A key press written as in the menus: `Ctrl+Shift+C`, `Space`, `F1`. */
export function keyName({ key, ctrlKey, shiftKey }: Press): string {
  const name = NAMES[key] ?? (key.length === 1 ? key.toUpperCase() : key);
  return (ctrlKey ? 'Ctrl+' : '') + (shiftKey ? 'Shift+' : '') + name;
}
