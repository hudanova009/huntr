import { TaskRecord } from '../api/haven-api';
import { en } from '../i18n/en';
import { id } from '../i18n/id';
import { isActive, landingPage, statusLabel } from './scan-status';

const scan = (status: string, verification_status?: string) =>
  ({ status, verification_status }) as TaskRecord;

describe('scan status', () => {
  it('keeps a finished scan active while its findings are being verified', () => {
    for (const verification of ['pending', 'running']) {
      const s = scan('achieved', verification);
      expect([isActive(s), statusLabel(id, s), landingPage(s)]).toEqual([true, 'Memverifikasi', 'progres']);
    }
  });

  it('opens the findings once everything is done', () => {
    for (const verification of ['done', 'skipped']) {
      const s = scan('achieved', verification);
      expect([isActive(s), statusLabel(id, s), landingPage(s)]).toEqual([false, 'Selesai', 'temuan']);
    }
  });

  it('opens the progress page for everything else', () => {
    const cases: [string, boolean, string, string][] = [
      ['open', false, 'Belum dimulai', 'Not started'],
      ['running', true, 'Berjalan', 'Running'],
      ['paused', false, 'Dijeda', 'Paused'],
      ['failed', false, 'Gagal', 'Failed'],
      ['cancelled', false, 'Dibatalkan', 'Cancelled'],
    ];
    for (const [status, active, indonesian, english] of cases) {
      const s = scan(status, 'pending');
      expect([isActive(s), statusLabel(id, s), statusLabel(en, s), landingPage(s)]).toEqual([
        active,
        indonesian,
        english,
        'progres',
      ]);
    }
  });
});
