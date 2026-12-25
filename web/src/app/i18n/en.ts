import { Dict } from './id';

const count = (n: number, one: string) => `${n} ${one}${n === 1 ? '' : 's'}`;

export const en: Dict = {
  app: { title: 'HAVEN — Website Security Testing', tagline: 'Website security testing' },
  common: {
    cancel: 'Cancel',
    close: 'Close',
    save: 'Save',
    delete: 'Delete',
    retry: 'Try again',
    loading: 'Loading…',
  },
  errors: {
    offline: 'HAVEN cannot be reached. Make sure it is still running.',
    unknown: (status) => `The request failed (code ${status}).`,
  },
  topbar: {
    home: 'Home',
    settings: 'Settings',
    aiMissing: 'AI is not set up',
    toLight: 'Use the light theme',
    toDark: 'Use the dark theme',
  },
  severity: { critical: 'Critical', high: 'High', medium: 'Medium', low: 'Low', info: 'Info' },
  findingStatus: {
    open: 'Open',
    confirmed: 'Confirmed',
    fixed: 'Fixed',
    false_positive: 'Not a vulnerability',
    duplicate: 'Duplicate',
    ignored: 'Ignored',
  },
  patchStatus: {
    proposed: 'Waiting for your decision',
    applied: 'Applied',
    verified_fixed: 'Proven closed',
    rejected: 'Rejected',
    rolled_back: 'Undone',
  },
  scanStatus: {
    open: 'Not started',
    running: 'Running',
    paused: 'Paused',
    verifying: 'Verifying',
    achieved: 'Finished',
    failed: 'Failed',
    cancelled: 'Cancelled',
  },
  time: {
    now: 'just now',
    minutes: (n) => `${count(n, 'minute')} ago`,
    hours: (n) => `${count(n, 'hour')} ago`,
    days: (n) => `${count(n, 'day')} ago`,
  },
};
