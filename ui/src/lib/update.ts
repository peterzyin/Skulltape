// What the update button says. Whether it is there at all is decided in src-tauri/src/update.rs.
import type { UpdateOffer } from './bindings/UpdateOffer';

type Button = { label: string; hint: string; disabled: boolean };

/** `exportingHere` is what this window knows already, before the backend has told it. */
export function updateButton({ version, progress, exporting }: UpdateOffer, exportingHere: boolean): Button {
  if (progress !== null) {
    const label = progress < 1 ? `Updating ${Math.min(99, Math.round(progress * 100))}%` : 'Restarting';
    return { label, hint: `Downloading version ${version}. Then Skulltape restarts.`, disabled: true };
  }
  const wait = exporting || exportingHere;
  return { label: 'Update', hint: wait ? `Version ${version} is ready. Wait for the export to finish.` : `Get version ${version}. Restarts Skulltape.`, disabled: wait };
}
