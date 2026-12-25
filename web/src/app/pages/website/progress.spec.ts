import { HttpErrorResponse } from '@angular/common/http';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { Observable, Subject, of, throwError } from 'rxjs';
import { ActiveScan, ActivityRecord, HuntrApi, StaticLeadsResponse } from '../../api/huntr-api';
import { scanStages } from '../../core/scan-status';
import { WebsiteStore } from '../../core/website-store';
import { id } from '../../i18n/id';
import { ConfirmService } from '../../ui/confirm';
import { activeScan, press, scan, site, textOf, type } from '../../testing';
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

  let working: ActiveScan[] = [];
  const noLeads = (): StaticLeadsResponse => ({ map: null, leads: [], counts: {} });
  let leads: StaticLeadsResponse = noLeads();

  function open(over: object, activity: ActivityRecord[] = [], nodes: object[] = [], others: object[] = []) {
    const ask = vi.fn(async () => true);
    const api = {
      activeScans: () => of({ limit: 2, scans: working }),
      getWebsite: vi.fn(() => of({ website: site(), scans: [scan({ progress: { percent: 40, total_goals: 2, assets_count: 5 }, ...over }), ...others.map((o) => scan(o))] })),
      finishTask: vi.fn(() => of({})),
      pauseFixes: vi.fn(() => of({ ok: true })),
      resumeFixes: vi.fn(() => of({ ok: true })),
      getTaskGraph: vi.fn(() => of({ nodes, edges: [] })),
      getTaskActivity: vi.fn(() => of({ activity, total: activity.length })),
      getStaticLeads: vi.fn(() => of(leads)),
      pauseTask: vi.fn(() => of({ ok: true })),
      startTask: vi.fn((): Observable<unknown> => of({ ok: true })),
      addHint: vi.fn(() => of({})),
    };
    TestBed.configureTestingModule({ providers: [provideRouter([]), WebsiteStore, { provide: HuntrApi, useValue: api }, { provide: ConfirmService, useValue: { ask } }] });
    TestBed.inject(WebsiteStore).open(1);
    TestBed.inject(WebsiteStore).selectScan(3);
    const fixture = TestBed.createComponent(Progress);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const buttons = () => [...el.querySelectorAll('button')].map(textOf);
    return { api, ask, fixture, el, buttons, text: () => textOf(el) };
  }
  afterEach(() => {
    leads = noLeads();
    TestBed.resetTestingModule();
  });

  it('shows static hints with proven and unproven badges', () => {
    leads = {
      map: { summary: '34 route; 8 tanpa penjaga' },
      leads: [
        { id: 1, status: 'belum_terbukti', vuln_class: 'otorisasi', route: 'GET /api/admin/users', file: 'server.js', line: 1, rule_id: 'missing-guard', severity: 'HIGH', summary: 'route', confirmed_by: null },
        { id: 2, status: 'terbukti', vuln_class: 'kripto-lemah', route: null, file: 'db.js', line: 3, rule_id: 'js/no-weak-crypto', severity: 'MEDIUM', summary: 'md5 lemah', confirmed_by: 9 },
      ],
      counts: { total: 2, terbukti: 1, belum_terbukti: 1 },
    };
    const { text } = open({ status: 'running' });
    const panel = text();
    expect(panel).toContain(id.staticLeads.title);
    expect(panel).toContain('GET /api/admin/users');
    expect(panel).toContain('db.js');
    expect(panel).toContain(id.staticLeads.proven);
    expect(panel).toContain(id.staticLeads.unproven);
  });

  it('hides the static-hints panel when there are none', () => {
    const { text } = open({ status: 'running' });
    expect(text()).not.toContain(id.staticLeads.title);
  });

  it('says how the verification ended, once it did', () => {
    const verification_summary = 'Verifikasi browser selesai: 1 terbukti. AI berhenti menjawab, jadi sisanya belum diperiksa.';
    expect(open({ verification_status: 'done', verification_summary }).text()).toContain('AI berhenti menjawab');
    TestBed.resetTestingModule();
    // Left over from before the scan went on.
    expect(open({ status: 'running', verification_status: 'pending', verification_summary }).text()).not.toContain('AI berhenti menjawab');
  });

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

  it('does not say that the AI works on a paused scan', () => {
    const { el } = open({ status: 'paused' }, [], [node(1, 'intent', 'running', { summary: 'Uji formulir login' })]);
    expect([...el.querySelectorAll('.now > :not(h2)')].map(textOf)).toEqual(['Tidak ada yang sedang dikerjakan.']);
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

  it('cannot continue while another scan of the website runs', () => {
    const { el } = open({ status: 'paused' }, [], [], [{ id: 9, status: 'running' }]);
    const button = [...el.querySelectorAll('button')].find((b) => textOf(b) === 'Lanjutkan')!;
    expect([button.disabled, button.title]).toEqual([true, 'Tunggu sampai scan yang berjalan selesai.']);
  });

  it('cannot go on with a paused scan while other websites fill every place', () => {
    working = [activeScan({ id: 7, website_name: 'Portal Desa' }), activeScan({ id: 5, website_name: 'Arsip' })];
    const FULL = 'Sudah ada 2 scan berjalan: Portal Desa (Scan #7), Arsip (Scan #5). Tunggu, jeda, atau selesaikan salah satunya, atau ubah batasnya di Pengaturan.';
    const { el } = open({ status: 'paused' });
    for (const name of ['Lanjutkan', 'Selesaikan scan']) {
      const button = [...el.querySelectorAll('button')].find((b) => textOf(b) === name)!;
      expect([name, button.disabled, button.title]).toEqual([name, true, FULL]);
    }
    expect(textOf(el.querySelector('.notice')!)).toContain(FULL);
    expect(el.querySelector('.notice a')?.getAttribute('href')).toBe('/pengaturan?tab=kecepatan');
    TestBed.resetTestingModule();
    // A scan that runs has its place.
    const own = open({ status: 'running' });
    expect([...own.el.querySelectorAll('button')].filter((b) => b.disabled && textOf(b) !== 'Kirim').map(textOf)).toEqual([]);
    expect(own.el.querySelector('.notice')).toBeNull();
    working = [];
  });

  it('looks again after the server refused', () => {
    const { api, fixture } = open({ status: 'paused' });
    api.startTask.mockReturnValue(throwError(() => new HttpErrorResponse({ status: 409 })));
    press(fixture, 'Lanjutkan');
    expect(api.getWebsite).toHaveBeenCalledTimes(2);
  });

  it('finishes a scan only after a second question', async () => {
    for (const status of ['running', 'paused']) {
      const { api, ask, fixture } = open({ status });
      ask.mockResolvedValue(false);
      press(fixture, 'Selesaikan scan');
      await fixture.whenStable();
      expect(api.finishTask).not.toHaveBeenCalled();
      ask.mockResolvedValue(true);
      press(fixture, 'Selesaikan scan');
      await fixture.whenStable();
      expect(api.finishTask.mock.calls).toEqual([[3]]);
      expect(api.getWebsite).toHaveBeenCalledTimes(2);
      TestBed.resetTestingModule();
    }
    expect(open({}).buttons()).not.toContain('Selesaikan scan');
  });

  it('cannot finish a paused scan while another one runs', () => {
    const { el } = open({ status: 'paused' }, [], [], [{ id: 9, status: 'running' }]);
    const finish = [...el.querySelectorAll('button')].find((b) => textOf(b) === 'Selesaikan scan')!;
    expect([finish.disabled, finish.title]).toEqual([true, 'Tunggu sampai scan yang berjalan selesai.']);
  });

  it('says why a scan ended', () => {
    const { el } = open({ status: 'achieved', verification_status: 'done', end_reason: 'owner' });
    expect(textOf(el.querySelector('.status .between')!)).toMatch(/^Selesai · \S/);
  });

  it('counts prepared fixes apart from the search, and pauses only them', () => {
    const fixes = { total: 5, ready: 2, failed: 1, pending: 2, retesting: 0 };
    const { api, fixture, el, text } = open({ progress: { percent: 100 }, fixes });
    expect(textOf(el.querySelector('.fixes')!)).toContain('Perbaikan disiapkan 2 dari 5');
    expect(textOf(el.querySelector('.fixes')!)).toContain('2 dari 5 · 1 gagal');
    expect(textOf(el.querySelector('.percent')!)).toBe('100%');
    api.getWebsite.mockReturnValue(of({ website: site(), scans: [scan({ fixes, fixes_paused: true })] }));
    press(fixture, 'Jeda perbaikan');
    expect(api.pauseFixes.mock.calls).toEqual([[3]]);
    fixture.detectChanges();
    expect(text()).toContain('Perbaikan dijeda.');
    press(fixture, 'Lanjutkan perbaikan');
    expect(api.resumeFixes.mock.calls).toEqual([[3]]);
    TestBed.resetTestingModule();
    expect(open({ fixes: { ...fixes, pending: 0 } }).buttons().join()).not.toContain('perbaikan');
    TestBed.resetTestingModule();
    expect(open({}).el.querySelector('.fixes')).toBeNull();
  });

  it('leaves the fixes of a paused scan to the scan', () => {
    const fixes = { total: 5, ready: 2, failed: 0, pending: 3, retesting: 0 };
    const { buttons, text } = open({ status: 'paused', fixes });
    expect(text()).toContain('Perbaikan dijeda.');
    expect(buttons().join()).not.toContain('perbaikan');
  });

  it('does not offer to go on with the fixes of an old scan', () => {
    const fixes = { total: 5, ready: 2, failed: 0, pending: 3, retesting: 0 };
    const { buttons, text } = open({ fixes, fixes_paused: true }, [], [], [{ id: 9 }]);
    expect(buttons().join()).not.toContain('perbaikan');
    expect(text()).toContain('Ini scan lama');
  });
});
