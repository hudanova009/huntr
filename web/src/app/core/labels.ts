import { Severity } from '../api/haven-api';
import { Dict } from '../i18n/id';
import { DICTS, Lang } from './language.service';

/** States of findings the owner decided not to deal with. */
export const SET_ASIDE = ['false_positive', 'ignored', 'duplicate'];
export const SEVERITIES: Severity[] = ['Critical', 'High', 'Medium', 'Low', 'Info'];

/** Unknown values are shown as they are. */
function lookup(texts: Record<string, string>, value: string): string {
  return texts[value.toLowerCase()] ?? value;
}

export const severityLabel = (t: Dict, value: string) => lookup(t.severity, value);
export const findingStatusLabel = (t: Dict, value: string) => lookup(t.findingStatus, value);
export const patchStatusLabel = (t: Dict, value: string) => lookup(t.patchStatus, value);

export function relativeTime(lang: Lang, iso: string, now = new Date()): string {
  const then = new Date(iso);
  if (Number.isNaN(then.getTime())) return '';
  const { time } = DICTS[lang];
  const minutes = Math.floor((now.getTime() - then.getTime()) / 60_000);
  if (minutes < 1) return time.now;
  if (minutes < 60) return time.minutes(minutes);
  if (minutes < 24 * 60) return time.hours(Math.floor(minutes / 60));
  const days = Math.floor(minutes / (24 * 60));
  if (days <= 30) return time.days(days);
  return then.toLocaleDateString(lang, { day: 'numeric', month: 'long', year: 'numeric' });
}
