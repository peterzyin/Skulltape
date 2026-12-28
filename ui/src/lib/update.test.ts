import { describe, expect, it } from 'vitest';
import { updateButton } from './update';

const offer = { version: '0.3.0', progress: null, exporting: false };

describe('updateButton', () => {
  it('names the version and says that Skulltape restarts', () =>
    expect(updateButton(offer, false)).toEqual({ label: 'Update', hint: 'Get version 0.3.0. Restarts Skulltape.', disabled: false }));
  it('waits for an export, of this window or an agent, and says so', () => {
    for (const button of [updateButton(offer, true), updateButton({ ...offer, exporting: true }, false)]) {
      expect(button.disabled).toBe(true);
      expect(button.hint).toContain('export');
    }
  });
  it('shows how far the download is, and takes no second click', () => {
    const at = (progress: number) => updateButton({ ...offer, progress }, false);
    expect([0, 0.29, 0.999, 1].map((p) => at(p).label)).toEqual(['Updating 0%', 'Updating 29%', 'Updating 99%', 'Restarting']);
    expect(at(0).disabled).toBe(true);
  });
});
