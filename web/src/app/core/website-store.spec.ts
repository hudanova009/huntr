import { HttpErrorResponse } from '@angular/common/http';
import { TestBed } from '@angular/core/testing';
import { Observable, of, throwError } from 'rxjs';
import { HavenApi } from '../api/haven-api';
import { scan, site } from '../testing';
import { WebsiteStore } from './website-store';

describe('WebsiteStore', () => {
  let answer: Observable<unknown>;
  let getWebsite: ReturnType<typeof vi.fn>;
  let activeScans: ReturnType<typeof vi.fn>;
  let store: WebsiteStore;
  const down = throwError(() => new HttpErrorResponse({ status: 0 }));
  const data = (...scans: unknown[]) => of({ website: site({ id: 1 }), scans });

  beforeEach(() => {
    vi.useFakeTimers();
    getWebsite = vi.fn(() => answer);
    activeScans = vi.fn(() => of());
    TestBed.configureTestingModule({ providers: [WebsiteStore, { provide: HavenApi, useValue: { getWebsite, activeScans } }] });
    store = TestBed.inject(WebsiteStore);
  });
  afterEach(() => vi.useRealTimers());

  it('shows the newest scan until one is chosen', () => {
    answer = data(scan({ id: 9 }), scan({ id: 4 }));
    store.open(1);
    expect([store.state(), store.scan()?.id]).toEqual(['ada', 9]);
    store.selectScan(4);
    expect(store.scan()?.id).toBe(4);
  });

  it('knows whether the chosen scan was followed by another', () => {
    answer = data(scan({ id: 9, status: 'open' }), scan({ id: 7 }), scan({ id: 5 }), scan({ id: 4 }));
    store.open(1);
    const newer = (id: number) => {
      store.selectScan(id);
      return store.newer()?.id;
    };
    expect([4, 7, 9].map(newer)).toEqual([7, undefined, undefined]);
  });

  it('does not show a scan of another website', () => {
    answer = data(scan({ id: 1 }));
    store.open(1);
    store.selectScan(3);
    expect([store.scanId(), store.scan(), store.loading()]).toEqual([3, null, false]);
  });

  it('knows when there is no such website', () => {
    answer = throwError(() => new HttpErrorResponse({ status: 404 }));
    store.open(8);
    expect(store.state()).toBe('tidak-ada');
    store.open(Number('abc'));
    expect([store.state(), getWebsite.mock.calls.length]).toEqual(['tidak-ada', 1]);
  });

  it('keeps the last data while HAVEN is down, and recovers by itself', () => {
    answer = data(scan({ status: 'running' }));
    store.open(1);
    answer = down;
    vi.advanceTimersByTime(4000);
    expect([store.offline(), store.website()?.name, store.state()]).toEqual([true, 'SP-Lapor', 'ada']);
    answer = data(scan());
    vi.advanceTimersByTime(4000);
    expect([store.offline(), store.scan()?.status]).toEqual([false, 'achieved']);
  });

  it('updates the list in the top bar after an action, not whenever it looks by itself', () => {
    answer = data(scan({ status: 'running' }));
    store.open(1);
    vi.advanceTimersByTime(8000);
    expect([getWebsite.mock.calls.length, activeScans.mock.calls.length]).toEqual([3, 1]);
    store.refresh();
    expect([getWebsite.mock.calls.length, activeScans.mock.calls.length]).toEqual([4, 2]);
  });

  it('recovers when HAVEN is down from the start', () => {
    answer = down;
    store.open(1);
    expect(store.state()).toBe('gagal');
    answer = data(scan());
    vi.advanceTimersByTime(4000);
    expect(store.state()).toBe('ada');
  });

  it('updates every four seconds only while a scan is active', () => {
    answer = data(scan({ status: 'running' }));
    store.open(1);
    const before = store.tick();
    vi.advanceTimersByTime(8000);
    expect([getWebsite.mock.calls.length, store.tick()]).toEqual([3, before + 2]);
    answer = data(scan());
    vi.advanceTimersByTime(4000);
    vi.advanceTimersByTime(60000);
    expect(getWebsite).toHaveBeenCalledTimes(4);
    store.refresh();
    expect(getWebsite).toHaveBeenCalledTimes(5);
  });

  it('keeps watching while fixes are prepared or tested, not while they are paused', () => {
    const fixes = { total: 2, ready: 1, failed: 0, pending: 1, retesting: 0 };
    answer = data(scan({ fixes }));
    store.open(1);
    expect(store.busy()).toBe(false);
    vi.advanceTimersByTime(4000);
    expect(getWebsite).toHaveBeenCalledTimes(2);
    answer = data(scan({ fixes: { ...fixes, pending: 0, retesting: 1 } }));
    vi.advanceTimersByTime(4000);
    vi.advanceTimersByTime(4000);
    expect(getWebsite).toHaveBeenCalledTimes(4);
    for (const over of [{ fixes, fixes_paused: true }, { fixes, status: 'paused' }]) {
      answer = data(scan(over));
      store.refresh();
      const before = getWebsite.mock.calls.length;
      vi.advanceTimersByTime(60000);
      expect(getWebsite).toHaveBeenCalledTimes(before);
    }
  });

  it('waits for a picture being taken', () => {
    answer = of({ website: site({ screenshot_pending: true }), scans: [] });
    store.open(1);
    answer = of({ website: site({ has_screenshot: true }), scans: [] });
    vi.advanceTimersByTime(4000);
    expect(store.website()?.has_screenshot).toBe(true);
    vi.advanceTimersByTime(60000);
    expect(getWebsite).toHaveBeenCalledTimes(2);
  });

  it('stops when the page is left', () => {
    answer = data(scan({ status: 'running' }));
    store.open(1);
    TestBed.resetTestingModule();
    vi.advanceTimersByTime(60000);
    expect(getWebsite).toHaveBeenCalledTimes(1);
  });

  it('waits while the tab is hidden', () => {
    answer = data(scan({ status: 'running' }));
    store.open(1);
    const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
    vi.advanceTimersByTime(20000);
    expect(getWebsite).toHaveBeenCalledTimes(1);
    hidden.mockRestore();
    vi.advanceTimersByTime(4000);
    expect(getWebsite).toHaveBeenCalledTimes(2);
  });

  it('forgets the previous website at once', () => {
    answer = data(scan({ id: 9 }));
    store.open(1);
    store.selectScan(9);
    answer = new Observable();
    store.open(2);
    expect([store.website(), store.scans(), store.scanId(), store.state()]).toEqual([null, [], null, 'memuat']);
  });
});
