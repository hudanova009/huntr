import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { of } from 'rxjs';
import { FindingRecord, HavenApi } from '../../api/haven-api';
import { WebsiteStore } from '../../core/website-store';
import { finding, press, scan, site, textOf } from '../../testing';
import { Findings } from './findings';

describe('Findings', () => {
  function open(list: FindingRecord[], over: object = {}) {
    const listFindings = vi.fn((_task: number) => of({ findings: list }));
    const api = {
      getWebsite: () => of({ website: site({ code_source: { configured: true, kind: 'local', root: 'D:/app' } }), scans: [scan({ id: 9 }), scan(over)] }),
      listFindings,
      listFindingPatches: () => of({ patches: [] }),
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
