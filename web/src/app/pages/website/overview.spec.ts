import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { of } from 'rxjs';
import { FindingRecord, HuntrApi, ScanComparison } from '../../api/huntr-api';
import { LanguageService } from '../../core/language.service';
import { WebsiteStore } from '../../core/website-store';
import { finding, scan, site, textOf } from '../../testing';
import { Overview } from './overview';

describe('Overview', () => {
  function open(over: object = {}, findings: FindingRecord[] = [], comparison?: Partial<ScanComparison>) {
    const api = {
      activeScans: () => of(),
      getWebsite: () => of({ website: site(), scans: [scan(over)] }),
      listFindings: () => of({ findings }),
      getComparison: () => of({ base: null, finished: true, labels: {}, gone: [], ...comparison }),
      setLanguage: () => of({}),
    };
    TestBed.configureTestingModule({ providers: [provideRouter([]), WebsiteStore, { provide: HuntrApi, useValue: api }] });
    TestBed.inject(WebsiteStore).open(1);
    const fixture = TestBed.createComponent(Overview);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    return { fixture, el, text: () => textOf(el) };
  }
  afterEach(() => {
    TestBed.inject(LanguageService).use('id').subscribe();
    TestBed.resetTestingModule();
  });

  it('says why the scan ended, in both languages', () => {
    const reasons = {
      goals_met: ['Semua tujuan terbukti', 'All goals were proven'],
      nothing_left: ['Tidak ada lagi yang bisa diuji', 'Nothing left to test'],
      budget: ['Batas pemakaian AI habis', 'The AI limit was reached'],
      owner: ['Diselesaikan oleh Anda', 'Finished by you'],
    };
    for (const [end_reason, [indonesian, english]] of Object.entries(reasons)) {
      const { fixture, text } = open({ end_reason });
      expect(text()).toContain(indonesian);
      TestBed.inject(LanguageService).use('en').subscribe();
      fixture.detectChanges();
      expect(text()).toContain(english);
      TestBed.inject(LanguageService).use('id').subscribe();
      TestBed.resetTestingModule();
    }
    expect(open().text()).not.toContain('Berakhir karena');
  });

  it('sums up what changed since the scan before', () => {
    const list = [1, 2, 3, 4, 5].map((id) => finding({ id })).concat(finding({ id: 6, status: 'false_positive' }));
    const labels = { 1: 'new', 2: 'new', 3: 'still', 4: 'still', 5: 'still', 6: 'still' } as const;
    const base = { id: 3, created_at: '' };
    expect(open({ id: 4 }, list, { base, labels, gone: [finding({ id: 9 })] }).text()).toContain('2 baru, 3 masih ada, 1 tidak muncul lagi dibanding Scan #3');
    TestBed.resetTestingModule();
    const during = open({ id: 4, status: 'running' }, list, { base, labels, finished: false }).text();
    expect(during).toContain('2 baru, 3 masih ada dibanding Scan #3');
    expect(during).not.toContain('tidak muncul lagi');
    TestBed.resetTestingModule();
    expect(open({}, list).text()).not.toContain('dibanding');
  });
});
