import { TaskRecord } from '../api/haven-api';
import { Dict } from '../i18n/id';

export type ScanPage = 'ringkasan' | 'progres' | 'temuan' | 'browser' | 'lalu-lintas' | 'persetujuan';

const isVerifying = (scan: TaskRecord) =>
  scan.status === 'achieved' && ['pending', 'running'].includes(scan.verification_status ?? '');

/** Whether HAVEN is still working on this scan. */
export const isActive = (scan: TaskRecord) => scan.status === 'running' || isVerifying(scan);

export function statusLabel(t: Dict, scan: TaskRecord): string {
  if (isVerifying(scan)) return t.scanStatus.verifying;
  return (t.scanStatus as Record<string, string>)[scan.status] ?? scan.status;
}

/** The page that matters most for a scan in this state. */
export const landingPage = (scan: TaskRecord): ScanPage =>
  scan.status === 'achieved' && !isVerifying(scan) ? 'temuan' : 'progres';
