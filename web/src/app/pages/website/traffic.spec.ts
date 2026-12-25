import { TestBed } from '@angular/core/testing';
import { Subject, of } from 'rxjs';
import { HuntrApi, TrafficExchange } from '../../api/huntr-api';
import { WebsiteStore } from '../../core/website-store';
import { press, scan, site, textOf, type } from '../../testing';
import { Traffic } from './traffic';

const exchange = (id: string, over: Partial<TrafficExchange> = {}): TrafficExchange => ({
  id,
  method: 'GET',
  url: `http://127.0.0.1:3000/${id}`,
  host: '127.0.0.1:3000',
  status_code: 200,
  content_type: 'text/html',
  req_head: 'GET / HTTP/1.1',
  resp_head: 'HTTP/1.1 200 OK',
  req_len: 0,
  resp_len: 0,
  duration_ms: 12,
  captured_at: '2026-12-25T00:00:00Z',
  ...over,
});

describe('Traffic', () => {
  function open() {
    const api = {
      activeScans: () => of(),
      getWebsite: () => of({ website: site(), scans: [scan({ id: 3 }), scan({ id: 2 })] }),
      searchTraffic: vi.fn((q: { task_id?: number }) => of({ exchanges: [exchange(`scan${q.task_id}`)] })),
      getTrafficDetail: vi.fn((id: string) => of({ exchange: exchange(id), request_body: '', response_body: 'isi jawaban' })),
      replayTraffic: vi.fn(() => of({ replayed: exchange('ulang', { status_code: 403 }) })),
    };
    TestBed.configureTestingModule({ providers: [WebsiteStore, { provide: HuntrApi, useValue: api }] });
    const store = TestBed.inject(WebsiteStore);
    store.open(1);
    store.selectScan(3);
    const fixture = TestBed.createComponent(Traffic);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    return { api, store, fixture, el, text: () => textOf(el) };
  }

  it('asks only for records of the chosen scan', () => {
    const { api, store, fixture, text } = open();
    type(fixture, 'q', 'login');
    press(fixture, 'Cari');
    store.selectScan(2);
    fixture.detectChanges();
    expect(api.searchTraffic.mock.calls.map(([q]) => q.task_id)).toEqual([3, 3, 2]);
    expect(api.searchTraffic.mock.calls[1][0]).toEqual({ task_id: 3, host: '', q: 'login' });
    expect(text()).toContain('/scan2');
    expect(text()).not.toContain('/scan3');
  });

  it('closes the open record when another scan is chosen', () => {
    const { store, fixture, text } = open();
    press(fixture, 'GET');
    expect(text()).toContain('isi jawaban');
    store.selectScan(2);
    fixture.detectChanges();
    expect(text()).not.toContain('isi jawaban');
  });

  it('shows the record pressed last, whatever answers last', () => {
    const { api, store, fixture, el, text } = open();
    api.searchTraffic.mockReturnValue(of({ exchanges: [exchange('satu'), exchange('dua')] }));
    store.refresh();
    fixture.detectChanges();
    const slow = new Subject<{ exchange: TrafficExchange; request_body: string; response_body: string }>();
    api.getTrafficDetail.mockReturnValueOnce(slow);
    const rows = [...el.querySelectorAll<HTMLButtonElement>('.list button')];
    rows[0].click();
    rows[1].click();
    slow.next({ exchange: exchange('satu'), request_body: '', response_body: 'isi satu' });
    fixture.detectChanges();
    expect(text()).toContain('isi jawaban');
    expect(text()).not.toContain('isi satu');
  });

  it('never shows the answer of a repeated request under another record', () => {
    const { api, fixture, el, text } = open();
    press(fixture, 'GET');
    const slow = new Subject<{ replayed: TrafficExchange }>();
    api.replayTraffic.mockReturnValue(slow);
    press(fixture, 'Kirim ulang');
    el.querySelector<HTMLButtonElement>('.list button')!.click();
    slow.next({ replayed: exchange('ulang', { status_code: 403 }) });
    fixture.detectChanges();
    expect(text()).not.toContain('Jawaban: 403');
    expect([...el.querySelectorAll('button')].find((b) => textOf(b) === 'Kirim ulang')!.disabled).toBe(false);
  });

  it('sends a record again and tells the answer', () => {
    const { api, fixture, text } = open();
    press(fixture, 'GET');
    press(fixture, 'Kirim ulang');
    expect(api.replayTraffic.mock.calls).toEqual([['scan3']]);
    expect(text()).toContain('Jawaban: 403');
    expect(api.searchTraffic).toHaveBeenCalledTimes(2);
  });
});
