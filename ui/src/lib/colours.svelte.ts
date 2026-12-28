// The theme that the windows show. All of them follow the last one that was shown, also while the settings
// window only tries it. What counts is in the settings; the copy here is for the time before they are read.
import type { Theme } from './bindings/Theme';
import { dress } from './theme';

const KEY = 'theme';

class Colours {
  now = $state.raw<Theme | null>(null);

  show(theme: Theme) {
    if (theme.background === this.now?.background && theme.accent === this.now.accent) return;
    this.now = { background: theme.background, accent: theme.accent };
    dress(document.documentElement.style, this.now);
    localStorage.setItem(KEY, JSON.stringify(this.now));
  }

  /** Shows what another window, or the last start, left. */
  follow() {
    try {
      const theme = JSON.parse(localStorage.getItem(KEY) ?? 'null') as Partial<Theme> | null;
      const { background = '', accent = '' } = theme ?? {};
      if ([background, accent].every((c) => /^#[0-9a-f]{6}$/i.test(c))) this.show({ background, accent });
    } catch {
      // The settings follow soon.
    }
  }
}

export const colours = new Colours();
