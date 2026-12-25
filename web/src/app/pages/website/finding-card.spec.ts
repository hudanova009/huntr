import { HttpErrorResponse } from '@angular/common/http';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { Subject, of, throwError } from 'rxjs';
import { CodeSourceSummary, FindingPatchRecord, FindingRecord, HavenApi } from '../../api/haven-api';
import { ConfirmService } from '../../ui/confirm';
import { finding, patch, press, textOf } from '../../testing';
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
      generateFindingPatch: vi.fn(() => of({ patch: patch() })),
      applyPatch: vi.fn(() => of({ ok: true })),
      rejectPatch: vi.fn(() => of({ ok: true })),
      retestPatch: vi.fn(() => of({ ok: true, retest_result: '' })),
      rollbackPatch: vi.fn(() => of({ ok: true })),
      updateFindingStatus: vi.fn(() => of({ finding: finding() })),
    };
    TestBed.configureTestingModule({
      providers: [provideRouter([]), { provide: HavenApi, useValue: api }, { provide: ConfirmService, useValue: { ask } }],
    });
  });

  function open(over: Partial<FindingRecord> = {}, codeSource = LOCAL) {
    const fixture = TestBed.createComponent(FindingCard);
    fixture.componentRef.setInput('finding', finding(over));
    fixture.componentRef.setInput('codeSource', codeSource);
    fixture.componentRef.setInput('websiteId', 2);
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

  it('keeps preparing a fix while another page is open', () => {
    patches = [];
    const slow = new Subject<{ patch: FindingPatchRecord }>();
    api['generateFindingPatch'].mockReturnValue(slow);
    const first = open();
    press(first.fixture, 'Siapkan perbaikan');
    first.fixture.destroy();
    const { fixture, text, button } = open();
    expect(text()).toContain('Mencari kode penyebab…');
    expect(button('Siapkan perbaikan')).toBeUndefined();
    patches = [patch()];
    slow.next({ patch: patch() });
    slow.complete();
    fixture.detectChanges();
    expect(text()).not.toContain('Mencari kode penyebab…');
    expect(text()).toContain('server.js');
    expect(api['generateFindingPatch']).toHaveBeenCalledTimes(1);
  });

  it('says why no fix could be prepared and offers another try', () => {
    patches = [];
    api['generateFindingPatch'].mockReturnValue(refused('AI belum diatur.'));
    const { fixture, text } = open();
    press(fixture, 'Siapkan perbaikan');
    expect(text()).toContain('AI belum diatur.');
    press(fixture, 'Coba lagi');
    expect(api['generateFindingPatch']).toHaveBeenCalledTimes(2);
  });

  it('asks for the code source first', () => {
    patches = [];
    const { el, text, button } = open({}, { configured: false, kind: 'none', root: '' });
    expect(text()).toContain('Sumber kode belum diatur');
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
    patches = [patch({ id: 8, file_path: 'baru.js' }), patch({ status: 'rolled_back' })];
    press(fixture, 'Siapkan perbaikan lain');
    expect(api['generateFindingPatch'].mock.calls).toEqual([[5]]);
    fixture.detectChanges();
    expect(text()).toContain('baru.js');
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
