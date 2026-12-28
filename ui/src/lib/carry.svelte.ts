// Clips on their way from the list into the timeline. By pointer events, because the window takes files that
// are dragged in from Windows for itself.
import { app } from './app.svelte';
import type { Clip } from './bindings/Clip';
import { gapAt } from './montage';
import { CLICK_PX, follow } from './pointer';

class Carry {
  clips = $state.raw<Clip[]>([]);
  x = $state(0);
  y = $state(0);
  /** Between which clips of the timeline they would go, `null` while they are not over it. */
  gap = $state<number | null>(null);

  /** `clicked` if the pointer did not move. */
  start(e: PointerEvent, clips: () => Clip[], clicked: () => void) {
    const [x, y] = [e.clientX, e.clientY];
    follow(
      e,
      (m) => {
        if (!this.clips.length && (Math.hypot(m.clientX - x, m.clientY - y) < CLICK_PX || app.extending)) return;
        if (!this.clips.length) this.clips = clips();
        [this.x, this.y] = [m.clientX, m.clientY];
        this.gap = this.#gap();
      },
      (released) => {
        const { clips, gap } = this;
        this.clips = [];
        this.gap = null;
        if (!released) return;
        if (!clips.length) clicked();
        else if (gap !== null) void app.add(clips, gap);
      },
    );
  }

  #gap(): number | null {
    const axis = document.elementFromPoint(this.x, this.y)?.closest('.timeline')?.querySelector('.axis');
    if (!axis || !app.clip) return null;
    const { left, width } = axis.getBoundingClientRect();
    const { reel } = app;
    const place = (this.x - left) / width;
    return reel.montage ? gapAt(reel.blocks, place * reel.widthMs) : Number(place > 0.5);
  }
}

export const carry = new Carry();
