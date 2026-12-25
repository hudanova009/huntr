import { TaskRecord } from '../api/haven-api';
import { Dict } from '../i18n/id';

export type ScanPage = 'ringkasan' | 'progres' | 'temuan' | 'browser' | 'lalu-lintas' | 'persetujuan';

const isVerifying = (scan: TaskRecord) =>
  scan.status === 'achieved' && ['pending', 'running'].includes(scan.verification_status ?? '');

/** Whether HAVEN is still working on this scan. */
export const isActive = (scan: TaskRecord) => scan.status === 'running' || isVerifying(scan);

/** Its fixes stand still, by themselves or with the whole scan. */
export const fixesPaused = (scan: TaskRecord) => !!scan.fixes_paused || scan.status === 'paused';

/** Whether anything about the scan can change by itself. */
export const isChanging = (scan: TaskRecord) =>
  isActive(scan) || !!scan.fixes?.retesting || (!!scan.fixes?.pending && !fixesPaused(scan));

/** Whether a scan that stopped can go on. */
export const canResume = (scan: TaskRecord) => !isActive(scan) && scan.status !== 'achieved';

export function statusLabel(t: Dict, scan: TaskRecord): string {
  if (isVerifying(scan)) return t.scanStatus.verifying;
  return (t.scanStatus as Record<string, string>)[scan.status] ?? scan.status;
}

/** Why the search ended; empty when that is not known. */
export const endReason = (t: Dict, scan: TaskRecord) =>
  (scan.status === 'achieved' && (t.endReasons as Record<string, string>)[scan.end_reason ?? '']) || '';

/** The page that matters most for a scan in this state. */
export const landingPage = (scan: TaskRecord): ScanPage =>
  scan.status === 'achieved' && !isVerifying(scan) ? 'temuan' : 'progres';

/** Where choosing a scan leads: the scan page open at `url` stays, elsewhere the one that matters most. */
export const scanLink = (url: string, scan: TaskRecord): unknown[] =>
  ['/website', scan.website_id, 'scan', scan.id, /\/scan\/\d+\/([a-z-]+)/.exec(url)?.[1] ?? landingPage(scan)];

export interface ScanStage {
  label: string;
  state: 'selesai' | 'jalan' | 'dijeda' | 'menunggu';
}

/** The way of a scan from start to end, with the step it is on. */
export function scanStages(t: Dict, scan: TaskRecord): ScanStage[] {
  const p = scan.progress;
  const achieved = scan.status === 'achieved';
  const steps: [string, boolean][] = [
    [t.stages.goals, achieved || (p?.total_goals ?? 0) > 0],
    [t.stages.mapping, achieved || (p?.assets_count ?? 0) > 0],
    [t.stages.testing, achieved],
    [t.stages.verifying, achieved && !isVerifying(scan)],
  ];
  const current = steps.findIndex(([, done]) => !done);
  const now = isActive(scan) ? 'jalan' : scan.status === 'paused' ? 'dijeda' : 'menunggu';
  return steps.map(([label], i) => ({
    label,
    state: current < 0 || i < current ? 'selesai' : i === current ? now : 'menunggu',
  }));
}
