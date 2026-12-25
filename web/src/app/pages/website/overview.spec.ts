import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { of } from 'rxjs';
import { FindingRecord, HavenApi } from '../../api/haven-api';
import { LanguageService } from '../../core/language.service';
import { WebsiteStore } from '../../core/website-store';
import { scan, site, textOf } from '../../testing';
import { Overview } from './overview';

describe('Overview', () => {
  function open(over: object = {}, findings: FindingRecord[] = []) {
    const api = {
      getWebsite: () => of({ website: site(), scans: [scan(over)] }),
      listFindings: () => of({ findings }),
      setLanguage: () => of({}),
    };
    TestBed.configureTestingModule({ providers: [provideRouter([]), WebsiteStore, { provide: HavenApi, useValue: api }] });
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
});
