import { TestBed } from '@angular/core/testing';
import { Subject, of } from 'rxjs';
import { HuntrApi, PendingApproval } from '../../api/huntr-api';
import { WebsiteStore } from '../../core/website-store';
import { press, scan, site, textOf } from '../../testing';
import { Approvals } from './approvals';

const item = (id: number, over: Partial<PendingApproval> = {}): PendingApproval => ({
  id,
  exploration_id: 3,
  agent_name: 'worker-1',
  tool_name: 'bash_exec',
  input_json: '{"command":"nmap 127.0.0.1"}',
  reason: 'Perlu izin',
  status: 'pending',
  created_at: '2026-12-25T00:00:00Z',
  ...over,
});

describe('Approvals', () => {
  function open(list: PendingApproval[]) {
    const api = {
      activeScans: () => of(),
      getWebsite: vi.fn(() => of({ website: site(), scans: [scan({ id: 3 })] })),
      listPendingApprovals: vi.fn(() => of({ pending: list })),
      decideApproval: vi.fn((_id: number, _yes: boolean) => of({ ok: true })),
    };
    TestBed.configureTestingModule({ providers: [WebsiteStore, { provide: HuntrApi, useValue: api }] });
    TestBed.inject(WebsiteStore).open(1);
    const fixture = TestBed.createComponent(Approvals);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    return { api, fixture, el, text: () => textOf(el) };
  }

  it('shows only approvals of this scan, waiting ones apart from the past', () => {
    const { api, el, text } = open([item(8), item(5, { status: 'denied' }), item(4, { status: 'approved' })]);
    expect(api.listPendingApprovals.mock.calls).toEqual([[{ task_id: 3, all: true }]]);
    expect(text()).toContain('nmap 127.0.0.1');
    expect(el.querySelectorAll('.waiting').length).toBe(1);
    expect(textOf(el.querySelector('.past')!)).toMatch(/Ditolak.*Diizinkan/);
    expect(el.querySelectorAll('.past button').length).toBe(0);
  });

  it('allows once, then updates the page and the menu', () => {
    const { api, fixture } = open([item(8)]);
    const slow = new Subject<{ ok: boolean }>();
    api.decideApproval.mockReturnValue(slow);
    press(fixture, 'Izinkan');
    press(fixture, 'Izinkan');
    expect(api.decideApproval.mock.calls).toEqual([[8, true]]);
    slow.next({ ok: true });
    expect(api.getWebsite).toHaveBeenCalledTimes(2);
  });

  it('refuses', () => {
    const { api, fixture } = open([item(8)]);
    press(fixture, 'Tolak');
    expect(api.decideApproval.mock.calls).toEqual([[8, false]]);
  });

  it('says when nothing waits', () => {
    expect(open([]).text()).toContain('Tidak ada yang menunggu persetujuan');
  });

  it('shows details it cannot read as they are', () => {
    expect(open([item(8, { tool_name: 'x', input_json: 'bukan json' })]).text()).toContain('bukan json');
  });
});
