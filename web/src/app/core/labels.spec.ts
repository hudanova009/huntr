import { en } from '../i18n/en';
import { id } from '../i18n/id';
import { findingStatusLabel, patchStatusLabel, relativeTime, severityLabel } from './labels';

describe('labels', () => {
  it('names severities in both languages and shows unknown ones as they are', () => {
    expect([severityLabel(id, 'high'), severityLabel(en, 'High')]).toEqual(['Tinggi', 'High']);
    expect(severityLabel(id, 'Aneh')).toBe('Aneh');
  });

  it('names finding and fix statuses', () => {
    expect(findingStatusLabel(id, 'false_positive')).toBe('Bukan celah');
    expect(findingStatusLabel(en, 'fixed')).toBe('Fixed');
    expect(patchStatusLabel(id, 'proposed')).toBe('Menunggu keputusan');
    expect(patchStatusLabel(en, 'verified_fixed')).toBe('Proven closed');
  });

  it('tells how long ago something happened', () => {
    const now = new Date('2026-12-25T10:00:00Z');
    const ago = (seconds: number) => new Date(now.getTime() - seconds * 1000).toISOString();
    expect(relativeTime('id', ago(10), now)).toBe('baru saja');
    expect(relativeTime('id', ago(300), now)).toBe('5 menit lalu');
    expect(relativeTime('en', ago(300), now)).toBe('5 minutes ago');
    expect(relativeTime('en', ago(3600), now)).toBe('1 hour ago');
    expect(relativeTime('id', ago(3 * 86400), now)).toBe('3 hari lalu');
    expect(relativeTime('id', '2026-01-02T10:00:00Z', now)).toBe('2 Januari 2026');
    expect(relativeTime('id', ago(-60), now)).toBe('baru saja');
    expect(relativeTime('id', '', now)).toBe('');
  });
});
