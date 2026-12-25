import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { of } from 'rxjs';
import { FindingPatchRecord, FindingRecord, HavenApi, ScanComparison } from '../../api/haven-api';
import { WebsiteStore } from '../../core/website-store';
import { finding, patch, press, scan, site, textOf } from '../../testing';
import { Findings } from './findings';

const NOTHING: ScanComparison = { base: null, finished: true, labels: {}, gone: [] };

describe('Findings', () => {
  let patches: FindingPatchRecord[] = [];
  function open(list: FindingRecord[], over: object = {}, comparison = NOTHING) {
    const listFindings = vi.fn((_task: number) => of({ findings: list }));
    const api = {
      activeScans: () => of(),
      getWebsite: () => of({ website: site({ code_source: { configured: true, kind: 'local', root: 'D:/app' } }), scans: [scan({ id: 9, status: 'open' }), scan(over)] }),
      listFindings,
      getComparison: () => of(comparison),
      listFindingPatches: () => of({ patches }),
      applyPatch: () => {
        patches = [patch({ shared_with: [6], status: 'applied' })];
        return of({ ok: true });
      },
      reportUrl: (task: number, format: string) => `/api/tasks/${task}/report?format=${format}`,
    };
    TestBed.configureTestingModule({ providers: [provideRouter([]), WebsiteStore, { provide: HavenApi, useValue: api }] });
    const store = TestBed.inject(WebsiteStore);
    store.open(1);
    store.selectScan(3);
    const fixture = TestBed.createComponent(Findings);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const names = () => [...el.querySelectorAll('app-finding-card h2')].map(textOf);
    return { fixture, el, names, listFindings, text: () => textOf(el) };
  }
  afterEach(() => {
    patches = [];
    TestBed.resetTestingModule();
  });

  it('asks only for findings of the chosen scan', () => {
    const { listFindings } = open([]);
    expect(listFindings.mock.calls).toEqual([[3]]);
  });

  it('puts the most serious first', () => {
    const { names } = open([
      finding({ id: 1, severity: 'Low', name: 'rendah' }),
      finding({ id: 2, severity: 'Critical', name: 'kritis' }),
      finding({ id: 3, severity: 'High', name: 'tinggi' }),
    ]);
    expect(names()).toEqual(['kritis', 'tinggi', 'rendah']);
  });

  it('tells an empty scan apart from one still running', () => {
    expect(open([], { status: 'running' }).text()).toContain('Belum ada temuan. Scan masih berjalan.');
    TestBed.resetTestingModule();
    const { text } = open([]);
    expect(text()).toContain('Tidak ada temuan di scan ini.');
    expect(text()).toContain('Ini bukan jaminan website bebas celah.');
  });

  it('hides what was marked as ignored until asked', () => {
    const { fixture, names } = open([
      finding({ id: 1, name: 'nyata' }),
      finding({ id: 2, name: 'bukan', status: 'false_positive' }),
      finding({ id: 3, name: 'abaikan', status: 'ignored' }),
    ]);
    expect(names()).toEqual(['nyata']);
    press(fixture, 'Tampilkan yang diabaikan (2)');
    expect(names().length).toBe(3);
  });

  it('shows a confirmed fix on every finding it closes', () => {
    patches = [patch({ shared_with: [6] })];
    const { fixture, el } = open([finding({ id: 5 }), finding({ id: 6 })]);
    press(fixture, 'Konfirmasi & Terapkan', el.querySelector('app-finding-card'));
    fixture.detectChanges();
    const cards = [...el.querySelectorAll('app-finding-card')].map(textOf);
    expect(cards.map((c) => c.includes('Diterapkan'))).toEqual([true, true]);
  });

  it('labels findings by the scan before', () => {
    const base = { id: 2, created_at: '2026-12-24T00:00:00Z' };
    const list = [finding({ id: 1, name: 'satu' }), finding({ id: 2, name: 'dua' })];
    const { el } = open(list, {}, { base, finished: true, labels: { 1: 'new', 2: 'still' }, gone: [] });
    const cards = [...el.querySelectorAll('app-finding-card')].map(textOf);
    expect(cards.map((c) => /Baru|Masih ada/.exec(c)?.[0])).toEqual(['Masih ada', 'Baru']);
    expect(el.querySelector('.gone')).toBeNull();
    TestBed.resetTestingModule();
    expect(open(list).text()).not.toMatch(/Baru|Masih ada/);
  });

  it('lists what is no longer seen, without calling it fixed', () => {
    const gone = [finding({ id: 4, exploration_id: 2, name: 'hilang' })];
    const comparison = { base: { id: 2, created_at: '' }, finished: true, labels: {}, gone };
    for (const list of [[], [finding()]]) {
      const { el } = open(list, {}, comparison);
      const section = textOf(el.querySelector('.gone')!);
      expect(section).toContain('Tidak muncul lagi');
      expect(section).toContain('Ini bukan bukti sudah diperbaiki.');
      expect(section).toContain('hilang');
      expect(el.querySelector('.gone a')!.getAttribute('href')).toBe('/website/1/scan/2/temuan');
      TestBed.resetTestingModule();
    }
  });

  it('filters by kind', () => {
    const { fixture, names } = open([finding({ id: 1, name: 'celah' }), finding({ id: 2, name: 'tombol', finding_type: 'fungsional' })]);
    press(fixture, 'Fungsional');
    expect(names()).toEqual(['tombol']);
    press(fixture, 'Keamanan');
    expect(names()).toEqual(['celah']);
    press(fixture, 'Semua');
    expect(names().length).toBe(2);
  });

  it('offers the report of this scan in three formats', () => {
    const { fixture, el } = open([finding()]);
    press(fixture, 'Unduh laporan');
    const links = [...el.querySelectorAll('a[href*="/report"]')].map((a) => a.getAttribute('href'));
    expect(links).toEqual(['md', 'csv', 'json'].map((f) => `/api/tasks/3/report?format=${f}`));
  });
});
