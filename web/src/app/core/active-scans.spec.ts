import { HttpErrorResponse } from '@angular/common/http';
import { TestBed } from '@angular/core/testing';
import { Observable, Subject, of, throwError } from 'rxjs';
import { ActiveScan, HuntrApi } from '../api/huntr-api';
import { activeScan } from '../testing';
import { ActiveScans } from './active-scans';

describe('ActiveScans', () => {
  let answer: Observable<{ limit: number; scans: ActiveScan[] }>;
  let ask: ReturnType<typeof vi.fn>;
  const list = (...scans: ActiveScan[]) => of({ limit: 2, scans });
  const down = throwError(() => new HttpErrorResponse({ status: 0 }));

  function start(): ActiveScans {
    ask = vi.fn(() => answer);
    TestBed.configureTestingModule({ providers: [{ provide: HuntrApi, useValue: { activeScans: ask } }] });
    return TestBed.inject(ActiveScans);
  }
  const hide = (hidden: boolean) => {
    vi.spyOn(document, 'hidden', 'get').mockReturnValue(hidden);
    document.dispatchEvent(new Event('visibilitychange'));
  };

  beforeEach(() => vi.useFakeTimers());
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it('asks every five seconds while something works, and every thirty when nothing does', () => {
    answer = list(activeScan({ active: false }));
    const active = start();
    expect([active.known(), active.scans().length, active.active().length]).toEqual([true, 1, 0]);
    vi.advanceTimersByTime(10_000);
    expect(ask).toHaveBeenCalledTimes(3);
    answer = list();
    vi.advanceTimersByTime(5_000);
    vi.advanceTimersByTime(29_000);
    expect(ask).toHaveBeenCalledTimes(4);
    vi.advanceTimersByTime(1_000);
    expect(ask).toHaveBeenCalledTimes(5);
  });

  it('does not ask while the tab is hidden, and at once when it is shown again', () => {
    answer = list(activeScan());
    start();
    hide(true);
    vi.advanceTimersByTime(60_000);
    expect(ask).toHaveBeenCalledTimes(1);
    hide(false);
    expect(ask).toHaveBeenCalledTimes(2);
    vi.advanceTimersByTime(5_000);
    expect(ask).toHaveBeenCalledTimes(3);
  });

  it('knows nothing before the first answer and while HUNTR is down', () => {
    answer = new Subject();
    const active = start();
    expect([active.known(), active.full()]).toEqual([false, false]);
    answer = list(activeScan(), activeScan({ id: 8 }));
    active.refresh();
    expect([active.known(), active.full()]).toEqual([true, true]);
    answer = down;
    vi.advanceTimersByTime(5_000);
    expect([active.known(), active.full(), active.scans()]).toEqual([false, false, []]);
    answer = list();
    vi.advanceTimersByTime(5_000);
    expect([active.known(), active.full()]).toEqual([true, false]);
  });

  it('counts only active scans against the limit', () => {
    answer = list(activeScan(), activeScan({ id: 8, active: false }));
    expect(start().full()).toBe(false);
  });

  it('ignores an old answer that comes after a newer question', () => {
    const slow = new Subject<{ limit: number; scans: ActiveScan[] }>();
    answer = slow;
    const active = start();
    answer = list(activeScan({ id: 9 }));
    active.refresh();
    slow.next({ limit: 2, scans: [] });
    expect(active.scans().map((s) => s.id)).toEqual([9]);
    vi.advanceTimersByTime(5_000);
    expect(ask).toHaveBeenCalledTimes(3); // one timer, not two
  });
});
