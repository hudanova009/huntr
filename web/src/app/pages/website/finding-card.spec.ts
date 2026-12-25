import { HttpErrorResponse } from '@angular/common/http';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { Subject, of, throwError } from 'rxjs';
import { CodeSourceSummary, FindingPatchRecord, FindingRecord, HuntrApi } from '../../api/huntr-api';
import { ConfirmService } from '../../ui/confirm';
import { finding, fixJob, patch, press, scan, textOf } from '../../testing';
import { FindingCard } from './finding-card';

const LOCAL: CodeSourceSummary = { configured: true, kind: 'local', root: 'D:/app' };
const refused = (error: string) => throwError(() => new HttpErrorResponse({ status: 409, error: { error } }));

describe('FindingCard', () => {
  let patches: FindingPatchRecord[];
  let api: Record<string, ReturnType<typeof vi.fn>>;
  let ask: ReturnType<typeof vi.fn>;

  beforeEach(() => {
    patches = [patch()];
    ask = vi.fn(async () => true);
    api = {
      listFindingPatches: vi.fn(() => of({ patches })),
      askForFix: vi.fn(() => of({ fix: fixJob({ state: 'queued' }) })),
      applyPatch: vi.fn(() => of({ ok: true })),
      rejectPatch: vi.fn(() => of({ ok: true })),
      retestPatch: vi.fn(() => of({ ok: true, retest_result: '' })),
      rollbackPatch: vi.fn(() => of({ ok: true })),
      updateFindingStatus: vi.fn(() => of({ finding: finding() })),
    };
    TestBed.configureTestingModule({
      providers: [provideRouter([]), { provide: HuntrApi, useValue: api }, { provide: ConfirmService, useValue: { ask } }],
    });
  });

  function open(over: Partial<FindingRecord> = {}, codeSource = LOCAL, inputs: Record<string, unknown> = {}) {
    const fixture = TestBed.createComponent(FindingCard);
    fixture.componentRef.setInput('finding', finding(over));
    fixture.componentRef.setInput('codeSource', codeSource);
    fixture.componentRef.setInput('scan', scan({ website_id: 2 }));
    for (const [name, value] of Object.entries(inputs)) fixture.componentRef.setInput(name, value);
    const changed = vi.fn();
    fixture.componentInstance.changed.subscribe(changed);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const button = (text: string) => [...el.querySelectorAll('button')].find((b) => textOf(b).startsWith(text));
    return { fixture, el, changed, button, text: () => textOf(el) };
  }

  it('applies a fix with one click and no second question', () => {
    const slow = new Subject<{ ok: boolean }>();
    api['applyPatch'].mockReturnValue(slow);
    const { fixture, button, text, changed } = open();
    press(fixture, 'Konfirmasi & Terapkan');
    expect(button('Konfirmasi & Terapkan')!.disabled).toBe(true);
    expect(button('Tolak')!.disabled).toBe(true);
    button('Konfirmasi & Terapkan')!.click();
    expect(api['applyPatch'].mock.calls).toEqual([[7]]);
    expect(ask).not.toHaveBeenCalled();
    patches = [patch({ status: 'applied' })];
    slow.next({ ok: true });
    fixture.detectChanges();
    expect(text()).toContain('Diterapkan');
    expect(text()).toContain('Jalankan ulang aplikasi Anda bila perlu, lalu Scan ulang.');
    expect(changed).toHaveBeenCalled();
  });

  it('never applies anything by itself', () => {
    const { fixture } = open();
    fixture.componentRef.setInput('finding', finding({ status: 'open' }));
    fixture.detectChanges();
    expect(api['applyPatch']).not.toHaveBeenCalled();
  });

  it('says why a fix was not applied', () => {
    api['applyPatch'].mockReturnValue(refused('File sudah berubah, jadi perbaikan perlu dibuat ulang.'));
    const { fixture, text } = open();
    press(fixture, 'Konfirmasi & Terapkan');
    expect(text()).toContain('File sudah berubah, jadi perbaikan perlu dibuat ulang.');
    expect(text()).not.toContain('Diterapkan');
  });

  it('rejects a fix and leaves the code alone', () => {
    const { fixture, text, button } = open();
    patches = [patch({ status: 'rejected' })];
    press(fixture, 'Tolak');
    expect(api['rejectPatch'].mock.calls).toEqual([[7]]);
    expect(text()).toContain('Usulan ditolak. Kode Anda tidak diubah.');
    expect(button('Siapkan perbaikan')).toBeDefined();
    expect(button('Konfirmasi & Terapkan')).toBeUndefined();
  });

  it('shows that a fix is being prepared until it is there', () => {
    patches = [];
    for (const state of ['queued', 'working'] as const) {
      const { text, button } = open({ fix: fixJob({ state }) });
      expect(text()).toContain('Mencari kode…');
      expect(button('Siapkan perbaikan')).toBeUndefined();
    }
    const { fixture, text } = open({ fix: fixJob({ state: 'working' }) });
    patches = [patch()];
    fixture.componentRef.setInput('finding', finding({ fix: fixJob({ state: 'ready', updated_at: '2026-12-25T00:01:00Z' }) }));
    fixture.detectChanges();
    expect(text()).not.toContain('Mencari kode…');
    expect(text()).toContain('server.js');
  });

  it('says what a waiting fix waits for', () => {
    patches = [];
    const fix = fixJob({ state: 'queued', error: 'Batas pemakaian AI tercapai.' });
    expect(open({ fix }).text()).toContain('Batas pemakaian AI tercapai.');
    for (const over of [{ fixes_paused: true }, { status: 'paused' }]) {
      const { text } = open({ fix }, LOCAL, { scan: scan({ website_id: 2, ...over }) });
      expect(text()).toContain('Perbaikan dijeda.');
      expect(text()).not.toContain('Mencari kode…');
    }
  });

  it('says why no fix could be prepared and offers another try', () => {
    patches = [];
    const { fixture, text, changed } = open({ fix: fixJob({ state: 'failed', error: 'AI berhenti tanpa usulan.' }) });
    expect(text()).toContain('AI berhenti tanpa usulan.');
    press(fixture, 'Coba lagi');
    expect(api['askForFix'].mock.calls).toEqual([[5]]);
    expect(text()).toContain('Mencari kode…');
    expect(text()).not.toContain('AI berhenti tanpa usulan.');
    expect(changed).toHaveBeenCalled();
  });

  it('says why asking for a fix did not work', () => {
    patches = [];
    api['askForFix'].mockReturnValue(refused('Folder tidak ditemukan.'));
    const { fixture, text, button } = open();
    press(fixture, 'Siapkan perbaikan');
    expect(text()).toContain('Folder tidak ditemukan.');
    expect(button('Siapkan perbaikan')!.disabled).toBe(false);
  });

  it('says that a proposal was made again because the code changed', () => {
    patches = [patch({ stale: true })];
    const { fixture, text, button, el } = open({ fix: fixJob({ state: 'queued' }) });
    expect(text()).toContain('Kode di file ini berubah, jadi usulan baru sedang disiapkan.');
    expect(button('Konfirmasi & Terapkan')).toBeUndefined();
    patches = [patch({ stale: true, file_path: 'lama.js' }), patch({ id: 8, file_path: 'baru.js' })];
    fixture.componentRef.setInput('finding', finding({ fix: fixJob({ updated_at: '2026-12-25T00:01:00Z' }) }));
    fixture.detectChanges();
    expect(button('Konfirmasi & Terapkan')).toBeDefined();
    expect(textOf(el.querySelector('details.older')!)).toContain('lama.js');
  });

  it('keeps a fix that is in the code within reach', () => {
    patches = [patch({ id: 8, status: 'rejected' }), patch({ status: 'applied' })];
    const { button } = open({ fix: fixJob() });
    expect(button('Batalkan perbaikan')).toBeDefined();
  });

  it('marks what is not verified yet, but lets it be confirmed', () => {
    const { text, button } = open({ status: 'open', verification_status: 'unverified' });
    expect(text()).toContain('Belum diverifikasi');
    expect(button('Konfirmasi & Terapkan')!.disabled).toBe(false);
    expect(open().text()).not.toContain('Belum diverifikasi');
  });

  it('names the other findings a fix closes, and why', () => {
    patches = [patch({ shared_with: [4, 9], finding_id: 4 })];
    const { text } = open({ fix: fixJob({ note: 'Kueri yang sama dipakai di dua halaman.' }) });
    expect(text()).toContain('Perbaikan ini juga menutup temuan #4, #9.');
    expect(text()).toContain('Kueri yang sama dipakai di dua halaman.');
    patches = [patch()];
    expect(open().text()).not.toContain('juga menutup');
  });

  it('says that the code already has the fix', () => {
    patches = [];
    const { text, button } = open({ fix: fixJob({ note: 'restart' }) });
    expect(text()).toContain('Perbaikannya sudah ada di kode. Jalankan ulang aplikasi Anda, lalu scan ulang.');
    expect(button('Siapkan perbaikan lain')).toBeDefined();
  });

  it('tells new findings from known ones', () => {
    expect(open({}, LOCAL, { compared: 'new' }).text()).toContain('Baru');
    expect(open({}, LOCAL, { compared: 'still' }).text()).toContain('Masih ada');
    const { text } = open();
    expect(text()).not.toMatch(/Baru|Masih ada/);
  });

  it('says in which scan a decision was made', () => {
    expect(open({ status: 'false_positive', carried_from: 4 }).text()).toContain('Diputuskan di Scan #4');
  });

  it('does not name a scan for a decision made here', () => {
    expect(open({ status: 'false_positive', carried_from: null }).text()).not.toContain('Diputuskan');
  });

  it('shows how far a retest is and what it proved', () => {
    const show = (over: Partial<FindingPatchRecord>) => {
      patches = [patch({ status: 'applied', ...over })];
      return open();
    };
    const running = show({ retest_state: 'running' });
    expect(running.text()).toContain('Sedang diuji…');
    expect(running.button('Uji ulang')!.disabled).toBe(true);
    const cases = [
      { retest_state: 'closed', tone: 'ok', label: 'Sudah tertutup' },
      { retest_state: 'open', tone: 'bad', label: 'Masih terbuka' },
      { retest_state: 'unsure', tone: 'warn', label: 'Tidak pasti' },
    ] as const;
    for (const { retest_state, tone, label } of cases) {
      const { el, button } = show({ retest_state, retest_result: 'Karena begini.' });
      expect(textOf(el.querySelector(`.retest.${tone}`)!)).toBe(`${label}. Karena begini.`);
      expect(button('Uji ulang')!.disabled).toBe(false);
    }
    expect(show({}).el.querySelector('.retest')).toBeNull();
  });

  it('follows a retest until it ends', () => {
    patches = [patch({ status: 'applied' })];
    const { fixture, text } = open();
    patches = [patch({ status: 'applied', retest_state: 'running' })];
    press(fixture, 'Uji ulang');
    expect(api['retestPatch'].mock.calls).toEqual([[7]]);
    expect(text()).toContain('Sedang diuji…');
    patches = [patch({ status: 'verified_fixed', retest_state: 'closed' })];
    fixture.componentRef.setInput('finding', finding({ status: 'fixed' }));
    fixture.detectChanges();
    expect(text()).toContain('Sudah tertutup');
    expect(text()).not.toContain('Jalankan ulang aplikasi Anda');
  });

  it('cannot confirm fixes of an old scan, only undo them', () => {
    const old = { newer: scan({ id: 8, website_id: 2 }) };
    for (const [list, fix] of [
      [[patch()], fixJob()],
      [[patch({ status: 'rolled_back' })], fixJob()],
      [[], fixJob({ state: 'failed', error: 'x' })],
      [[], fixJob({ state: 'queued' })],
    ] as const) {
      patches = [...list];
      const { el, text } = open({ fix }, LOCAL, old);
      expect(text()).toContain('Ini scan lama, jadi perbaikannya tidak bisa dikonfirmasi lagi.');
      expect(el.querySelector('.fix a')!.getAttribute('href')).toBe('/website/2/scan/8/temuan');
      expect([...el.querySelectorAll('.fix button')].map(textOf)).toEqual([]);
      expect(text()).not.toContain('Mencari kode…');
    }
    patches = [patch({ status: 'applied' })];
    const { button, text } = open({}, LOCAL, old);
    expect(button('Batalkan perbaikan')).toBeDefined();
    expect(text()).not.toContain('Ini scan lama');
  });

  it('offers no fix for a finding that is closed', () => {
    patches = [];
    for (const status of ['false_positive', 'ignored', 'fixed']) {
      const { el } = open({ status, fix: fixJob({ state: 'queued' }) });
      expect(el.querySelector('.fix')).toBeNull();
    }
    patches = [patch({ status: 'verified_fixed' })];
    expect(open({ status: 'fixed' }).button('Batalkan perbaikan')).toBeDefined();
  });

  it('asks for the code source first', () => {
    patches = [];
    const { el, text, button } = open({}, { configured: false, kind: 'none', root: '' });
    expect(text()).toContain('Sumber kode belum diatur');
    expect(textOf(el.querySelector('.fix a')!)).toBe('Atur sumber kode');
    expect(button('Siapkan perbaikan')).toBeUndefined();
    expect(el.querySelector('a[href="/website/2/atur"]')).not.toBeNull();
  });

  it('asks before undoing a fix', async () => {
    patches = [patch({ status: 'applied' })];
    ask.mockResolvedValue(false);
    const { fixture } = open();
    press(fixture, 'Batalkan perbaikan');
    await fixture.whenStable();
    expect(api['rollbackPatch']).not.toHaveBeenCalled();
    ask.mockResolvedValue(true);
    press(fixture, 'Batalkan perbaikan');
    await fixture.whenStable();
    expect(api['rollbackPatch'].mock.calls).toEqual([[7]]);
  });

  it('can prepare another fix after one was undone', () => {
    patches = [patch({ status: 'rolled_back' })];
    const { fixture, text, button } = open();
    expect(button('Konfirmasi & Terapkan')).toBeDefined();
    press(fixture, 'Siapkan perbaikan lain');
    expect(api['askForFix'].mock.calls).toEqual([[5]]);
    expect(text()).toContain('Mencari kode…');
    expect(button('Siapkan perbaikan lain')).toBeUndefined();
  });

  it('can prepare another fix when the proposal no longer fits the file', () => {
    const { fixture, button } = open();
    expect(button('Siapkan perbaikan lain')).toBeUndefined();
    api['applyPatch'].mockReturnValue(refused('File sudah berubah, jadi perbaikan perlu dibuat ulang.'));
    press(fixture, 'Konfirmasi & Terapkan');
    expect(button('Siapkan perbaikan lain')).toBeDefined();
  });

  it('shows the newest fix; older ones stay behind a link', () => {
    patches = [patch({ id: 7, status: 'rejected', file_path: 'lama.js' }), patch({ id: 9, file_path: 'baru.js' })];
    const { fixture, el } = open();
    expect(textOf(el.querySelector('.fix')!)).toContain('baru.js');
    expect(textOf(el.querySelector('details.older')!)).toContain('lama.js');
    press(fixture, 'Konfirmasi & Terapkan');
    expect(api['applyPatch'].mock.calls).toEqual([[9]]);
  });

  it('shows a long proof only on request', () => {
    const poc = (n: number) => Array.from({ length: n }, (_, i) => `baris ${i}`).join('\n');
    expect(open({ poc: poc(12) }).el.querySelector<HTMLDetailsElement>('details.proof')!.open).toBe(true);
    expect(open({ poc: poc(13) }).el.querySelector<HTMLDetailsElement>('details.proof')!.open).toBe(false);
  });

  it('marks a finding as not a hole', () => {
    const { fixture, changed } = open();
    press(fixture, 'Tindakan lain');
    press(fixture, 'Bukan celah');
    expect(api['updateFindingStatus'].mock.calls).toEqual([[5, 'false_positive']]);
    expect(changed).toHaveBeenCalled();
  });
});
