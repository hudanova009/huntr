import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { Subject, of } from 'rxjs';
import { ActivityRecord, HavenApi } from '../../api/haven-api';
import { scanStages } from '../../core/scan-status';
import { WebsiteStore } from '../../core/website-store';
import { id } from '../../i18n/id';
import { press, scan, site, textOf, type } from '../../testing';
import { Progress } from './progress';

describe('scanStages', () => {
  const states = (over: object, progress: object = {}) =>
    scanStages(id, scan({ ...over, progress: { total_goals: 0, assets_count: 0, ...progress } })).map((s) => s.state);

  it('follows the scan', () => {
    expect(states({ status: 'open' })).toEqual(['menunggu', 'menunggu', 'menunggu', 'menunggu']);
    expect(states({ status: 'running' })).toEqual(['jalan', 'menunggu', 'menunggu', 'menunggu']);
    expect(states({ status: 'running' }, { total_goals: 3 })).toEqual(['selesai', 'jalan', 'menunggu', 'menunggu']);
    expect(states({ status: 'paused' }, { total_goals: 3, assets_count: 9 })).toEqual(['selesai', 'selesai', 'dijeda', 'menunggu']);
    expect(states({ verification_status: 'running' })).toEqual(['selesai', 'selesai', 'selesai', 'jalan']);
    expect(states({ verification_status: 'done' })).toEqual(['selesai', 'selesai', 'selesai', 'selesai']);
  });
});

describe('Progress', () => {
  const record = (n: number, over: Partial<ActivityRecord>): ActivityRecord => ({
    id: n,
    exploration_id: 3,
    kind: 'tool_use',
    tool: 'web_fetch',
    is_error: false,
    summary: '',
    detail: JSON.stringify({ url: `http://127.0.0.1:3000/${n}` }),
    input_tokens: 0,
    output_tokens: 0,
    created_at: '2026-12-25T00:00:00Z',
    ...over,
  });
  const node = (n: number, kind: string, state: string, payload: object) => ({ id: n, kind, state, payload, owner: 'worker-1' });

  function open(over: object, activity: ActivityRecord[] = [], nodes: object[] = []) {
    const api = {
      getWebsite: vi.fn(() => of({ website: site(), scans: [scan({ progress: { percent: 40, total_goals: 2, assets_count: 5 }, ...over })] })),
      getTaskGraph: vi.fn(() => of({ nodes, edges: [] })),
      getTaskActivity: vi.fn(() => of({ activity, total: activity.length })),
      pauseTask: vi.fn(() => of({ ok: true })),
      startTask: vi.fn(() => of({ ok: true })),
      addHint: vi.fn(() => of({})),
    };
    TestBed.configureTestingModule({ providers: [provideRouter([]), WebsiteStore, { provide: HavenApi, useValue: api }] });
    TestBed.inject(WebsiteStore).open(1);
    const fixture = TestBed.createComponent(Progress);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const buttons = () => [...el.querySelectorAll('button')].map(textOf);
    return { api, fixture, el, buttons };
  }
  afterEach(() => TestBed.resetTestingModule());

  it('pauses a running scan once, then updates', () => {
    const { api, fixture, buttons } = open({ status: 'running' });
    expect(buttons()).not.toContain('Lanjutkan');
    const slow = new Subject<{ ok: boolean }>();
    api.pauseTask.mockReturnValue(slow);
    press(fixture, 'Jeda');
    press(fixture, 'Jeda');
    expect(api.pauseTask.mock.calls).toEqual([[3]]);
    slow.next({ ok: true });
    expect(api.getWebsite).toHaveBeenCalledTimes(2);
  });

  it('continues a paused scan, then updates', () => {
    const { api, fixture, buttons } = open({ status: 'paused' });
    expect(buttons()).not.toContain('Jeda');
    press(fixture, 'Lanjutkan');
    expect(api.startTask.mock.calls).toEqual([[3]]);
    expect(api.getWebsite).toHaveBeenCalledTimes(2);
  });

  it('offers neither while verifying nor when finished', () => {
    for (const verification_status of ['running', 'done']) {
      const { buttons } = open({ verification_status });
      expect(buttons()).not.toContain('Jeda');
      expect(buttons()).not.toContain('Lanjutkan');
      TestBed.resetTestingModule();
    }
  });

  it('shows the latest activity first, and raw records on request', () => {
    const { fixture, el } = open({ status: 'running' }, [record(1, {}), record(2, { kind: 'tool_result', summary: 'mentah' }), record(3, {})]);
    const items = () => [...el.querySelectorAll('.activity li')].map(textOf);
    expect(items().map((i) => /GET \/\d/.exec(i)?.[0])).toEqual(['GET /3', 'GET /1']);
    press(fixture, 'Lengkap');
    expect(items().length).toBe(3);
    expect(items()[1]).toContain('mentah');
  });

  it('shows what the AI is working on', () => {
    const { el } = open({ status: 'running' }, [], [
      node(1, 'intent', 'running', { summary: 'Uji formulir login' }),
      node(2, 'intent', 'done', { summary: 'Petakan halaman' }),
    ]);
    expect(textOf(el.querySelector('.now')!)).toContain('Uji formulir login');
    expect(textOf(el.querySelector('.now')!)).not.toContain('Petakan halaman');
  });

  it('sends a hint, never an empty one', () => {
    const { api, fixture, el } = open({ status: 'running' });
    type(fixture, 'hint', '   ');
    press(fixture, 'Kirim');
    expect(api.addHint).not.toHaveBeenCalled();
    type(fixture, 'hint', ' Coba halaman ekspor ');
    press(fixture, 'Kirim');
    expect(api.addHint.mock.calls).toEqual([[3, 'Coba halaman ekspor']]);
    expect(el.querySelector<HTMLTextAreaElement>('[name="hint"]')!.value).toBe('');
  });

  it('does not carry a hint over to another scan', () => {
    const { api, fixture, el } = open({ status: 'running' });
    const store = TestBed.inject(WebsiteStore);
    api.getWebsite.mockReturnValue(of({ website: site(), scans: [scan({ status: 'running' }), scan({ id: 2, status: 'running' })] }));
    store.refresh();
    type(fixture, 'hint', 'Untuk scan 3');
    store.selectScan(2);
    fixture.detectChanges();
    expect(el.querySelector<HTMLTextAreaElement>('[name="hint"]')!.value).toBe('');
  });

  it('points to approvals that block the AI', () => {
    const { el } = open({ status: 'running', pending_approvals: 2 });
    expect(el.querySelector('.notice a')?.getAttribute('href')).toBe('/website/1/scan/3/persetujuan');
  });
});
