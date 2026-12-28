// Weapons as players know them, by their GSI name without `weapon_`.
import type { Kill } from './bindings/Kill';
import { ICONS } from './icons';

export const WEAPONS: Record<string, string> = {
  ak47: 'AK-47',
  aug: 'AUG',
  awp: 'AWP',
  bizon: 'PP-Bizon',
  cz75a: 'CZ75',
  deagle: 'Deagle',
  decoy: 'Decoy',
  elite: 'Dual Berettas',
  famas: 'FAMAS',
  fiveseven: 'Five-SeveN',
  flashbang: 'Flashbang',
  g3sg1: 'G3SG1',
  galilar: 'Galil',
  glock: 'Glock',
  hegrenade: 'HE grenade',
  hkp2000: 'P2000',
  incgrenade: 'Incendiary',
  inferno: 'Fire',
  m249: 'M249',
  m4a1: 'M4A4',
  m4a1_silencer: 'M4A1-S',
  mac10: 'MAC-10',
  mag7: 'MAG-7',
  molotov: 'Molotov',
  mp5sd: 'MP5-SD',
  mp7: 'MP7',
  mp9: 'MP9',
  negev: 'Negev',
  nova: 'Nova',
  p250: 'P250',
  p90: 'P90',
  revolver: 'R8',
  sawedoff: 'Sawed-Off',
  scar20: 'SCAR-20',
  sg556: 'SG 553',
  smokegrenade: 'Smoke',
  ssg08: 'Scout',
  taser: 'Zeus',
  tec9: 'Tec-9',
  ump45: 'UMP-45',
  usp_silencer: 'USP-S',
  xm1014: 'XM1014',
};

const isKnife = (weapon: string) => /^(knife|bayonet)/.test(weapon);

function weaponTitle(weapon: string): string {
  return isKnife(weapon) ? 'Knife' : (WEAPONS[weapon] ?? weapon.replaceAll('_', ' '));
}

/** Each weapon once, in the order used. */
export function weaponsUsed(kills: Kill[]): { title: string; weapon: string }[] {
  const used = new Map<string, string>();
  for (const { weapon } of kills) {
    const title = weaponTitle(weapon);
    if (title && !used.has(title)) used.set(title, weapon);
  }
  return [...used].map(([title, weapon]) => ({ title, weapon }));
}

/** None for a weapon that is newer than our icons. CS2 does not draw every knife. */
export const weaponIcon = (weapon: string): string | undefined => ICONS[weapon] ?? (isKnife(weapon) ? ICONS.knife : undefined);

export const killTitle = ({ weapon, headshot }: Kill) => (weaponTitle(weapon) || 'Kill') + (headshot ? ', headshot' : '');
