import { TestBed } from '@angular/core/testing';
import { of } from 'rxjs';
import { HavenApi, TrafficExchange } from '../../api/haven-api';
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
      getWebsite: () => of({ website: site(), scans: [scan({ id: 3 }), scan({ id: 2 })] }),
      searchTraffic: vi.fn((q: { task_id?: number }) => of({ exchanges: [exchange(`scan${q.task_id}`)] })),
      getTrafficDetail: vi.fn((id: string) => of({ exchange: exchange(id), request_body: '', response_body: 'isi jawaban' })),
      replayTraffic: vi.fn(() => of({ replayed: exchange('ulang', { status_code: 403 }) })),
    };
    TestBed.configureTestingModule({ providers: [WebsiteStore, { provide: HavenApi, useValue: api }] });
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

  it('sends a record again and tells the answer', () => {
    const { api, fixture, text } = open();
    press(fixture, 'GET');
    press(fixture, 'Kirim ulang');
    expect(api.replayTraffic.mock.calls).toEqual([['scan3']]);
    expect(text()).toContain('Jawaban: 403');
    expect(api.searchTraffic).toHaveBeenCalledTimes(2);
  });
});
