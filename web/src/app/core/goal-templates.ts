import { Dict } from '../i18n/id';
import { IconName } from '../ui/icon';

export type ScanTypeId = keyof Dict['scanTypes'];

/** Texts are in the dictionaries under `scanTypes`. */
export const GOAL_TEMPLATES: { id: ScanTypeId; icon: IconName }[] = [
  { id: 'web-owasp', icon: 'shield' },
  { id: 'auth-access', icon: 'lock' },
  { id: 'api-audit', icon: 'layers' },
  { id: 'recon-surface', icon: 'search' },
  { id: 'injection-focus', icon: 'target' },
  { id: 'race-logic', icon: 'activity' },
];

export const scanTypeName = (t: Dict, type: string): string =>
  (t.scanTypes as Record<string, { name: string }>)[type]?.name ?? t.scan.customType;
