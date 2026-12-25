import { HttpErrorResponse } from '@angular/common/http';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { Observable, of, throwError } from 'rxjs';
import { ActiveScan, HavenApi } from '../../api/haven-api';
import { ActiveScans } from '../../core/active-scans';
import { WebsiteStore } from '../../core/website-store';
import { activeScan, press, scan, site, textOf } from '../../testing';
import { StartScan } from './start-scan';

describe('StartScan', () => {
  let running: ActiveScan[];
  let created: Observable<unknown>;
  const two = [
    activeScan({ id: 7, website_id: 2, website_name: 'Portal Desa' }),
    activeScan({ id: 5, website_id: 4, website_name: 'Arsip' }),
  ];
  const FULL = 'Sudah ada 2 scan berjalan: Portal Desa (Scan #7), Arsip (Scan #5).';

  function open() {
    const createWebsiteScan = vi.fn(() => created);
    const api = {
      activeScans: () => of({ limit: 2, scans: running }),
      getWebsite: () => of({ website: site(), scans: [scan()] }),
      health: () => of(),
      createWebsiteScan,
    };
    TestBed.configureTestingModule({ providers: [provideRouter([]), WebsiteStore, { provide: HavenApi, useValue: api }] });
    TestBed.inject(WebsiteStore).open(1);
    const fixture = TestBed.createComponent(StartScan);
    fixture.componentRef.setInput('website', site());
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const start = () => [...el.querySelectorAll('button')].find((b) => textOf(b) === 'Mulai Scan')!;
    return { fixture, el, start, createWebsiteScan, now: TestBed.inject(ActiveScans) };
  }

  it('says which scans fill every place, and where to change that', () => {
    running = two;
    const { el, start } = open();
    expect(start().disabled).toBe(true);
    expect(textOf(el)).toContain(FULL);
    expect(el.querySelector('.notice a')?.getAttribute('href')).toBe('/pengaturan?tab=kecepatan');
  });

  it('can start as soon as a place is free', () => {
    running = two;
    const { fixture, el, start, now } = open();
    running = [two[0], { ...two[1], active: false }];
    now.refresh();
    fixture.detectChanges();
    expect([start().disabled, el.querySelector('.notice')]).toEqual([false, null]);
  });

  it('shows the reason once when the last place was just taken elsewhere, until one is free', () => {
    running = [two[0]];
    created = throwError(() => new HttpErrorResponse({ status: 409, error: { error: FULL } }));
    const { fixture, el, start, now, createWebsiteScan } = open();
    running = two;
    press(fixture, 'Mulai Scan', el);
    fixture.detectChanges();
    expect([createWebsiteScan.mock.calls.length, start().disabled]).toEqual([1, true]);
    expect(textOf(el).split(FULL).length - 1).toBe(1);
    running = [two[0]];
    now.refresh();
    fixture.detectChanges();
    expect([start().disabled, textOf(el).includes(FULL)]).toEqual([false, false]);
  });
});
