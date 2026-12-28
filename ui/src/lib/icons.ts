// CS2's own icons, by file name. They are Valve's and not under our license, see assets/cs2/README.md.
const files = import.meta.glob<string>('../assets/cs2/*.svg', { eager: true, query: '?url', import: 'default' });

export const ICONS: Record<string, string | undefined> = Object.fromEntries(
  Object.entries(files).map(([path, url]) => [path.replace(/^.*\/|\.svg$/g, ''), url]),
);
