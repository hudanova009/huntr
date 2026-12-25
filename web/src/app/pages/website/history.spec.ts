import { Component } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { Router, provideRouter } from '@angular/router';
import { Subject, of } from 'rxjs';
import { ActiveScan, HavenApi, TaskRecord } from '../../api/haven-api';
import { WebsiteStore } from '../../core/website-store';
import { Question, ConfirmService } from '../../ui/confirm';
import { activeScan, press, scan, site, textOf } from '../../testing';
import { History } from './history';

@Component({ template: '' })
class Blank {}

describe('History', () => {
  let scans: TaskRecord[];
  let yes: boolean;
  let working: ActiveScan[] = [];

  function open() {
    const ask = vi.fn(async (_q: Question) => yes);
    const api = {
      activeScans: () => of({ limit: 2, scans: working }),
      getWebsite: vi.fn(() => of({ website: site(), scans })),
      deleteTask: vi.fn((id: number) => {
        scans = scans.filter((s) => s.id !== id);
        return of({ ok: true });
      }),
      pauseTask: vi.fn(() => of({ ok: true })),
      startTask: vi.fn(() => of({ ok: true })),
    };
    TestBed.configureTestingModule({
      providers: [
        provideRouter([{ path: '**', component: Blank }]),
        WebsiteStore,
        { provide: HavenApi, useValue: api },
        { provide: ConfirmService, useValue: { ask } },
      ],
    });
    const store = TestBed.inject(WebsiteStore);
    store.open(1);
    const fixture = TestBed.createComponent(History);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const row = (id: number) => [...el.querySelectorAll('.scan')].find((r) => textOf(r).includes(`Scan #${id}`))!;
    const remove = async (id: number) => {
      press(fixture, 'Tindakan lain', row(id));
      press(fixture, 'Hapus', row(id));
      await fixture.whenStable();
      fixture.detectChanges();
    };
    return { api, ask, store, fixture, el, row, remove };
  }

  beforeEach(() => {
    yes = true;
    scans = [scan({ id: 9, progress: { findings_count: 4 } }), scan({ id: 3 })];
  });

  it('lists every scan with a link to its result', () => {
    const { row } = open();
    expect(textOf(row(9))).toContain('4 temuan');
    expect(row(9).querySelector('a')!.getAttribute('href')).toBe('/website/1/scan/9/temuan');
  });

  it('cannot continue a scan while another one runs', () => {
    scans = [scan({ id: 9, status: 'running' }), scan({ id: 3, status: 'paused' })];
    const { row } = open();
    const button = [...row(3).querySelectorAll('button')].find((b) => textOf(b) === 'Lanjutkan')!;
    expect(button.disabled).toBe(true);
  });

  it('cannot continue a scan while other websites fill every place', () => {
    scans = [scan({ id: 3, status: 'paused' })];
    working = [activeScan({ id: 7, website_name: 'Portal Desa' }), activeScan({ id: 5, website_name: 'Arsip' })];
    const { row } = open();
    const button = [...row(3).querySelectorAll('button')].find((b) => textOf(b) === 'Lanjutkan')!;
    expect([button.disabled, button.title]).toEqual([true, 'Sudah ada 2 scan berjalan: Portal Desa (Scan #7), Arsip (Scan #5). Tunggu, jeda, atau selesaikan salah satunya, atau ubah batasnya di Pengaturan.']);
    working = [];
  });

  it('warns that undo is lost only when fixes were applied', async () => {
    scans = [scan({ id: 9, applied_patches: 2 }), scan({ id: 3 })];
    yes = false;
    const { ask, api, remove } = open();
    await remove(9);
    expect(ask.mock.calls[0][0].message).toContain('2 perbaikan');
    expect(ask.mock.calls[0][0].message).toContain('.haven.bak');
    await remove(3);
    expect(ask.mock.calls[1][0].message).not.toContain('.haven.bak');
    expect(api.deleteTask).not.toHaveBeenCalled(); // both were answered with "no"
  });

  it('moves on to the newest scan left when the chosen one is deleted', async () => {
    const { store, remove, api } = open();
    store.selectScan(3);
    await remove(3);
    expect(api.deleteTask.mock.calls).toEqual([[3]]);
    expect(store.scan()?.id).toBe(9);
  });

  it('returns to the start of the website after the last scan', async () => {
    scans = [scan({ id: 3 })];
    const { remove } = open();
    await remove(3);
    await vi.waitFor(() => expect(TestBed.inject(Router).url).toBe('/website/1'));
  });

  it('pauses and continues a scan once', () => {
    scans = [scan({ id: 9, status: 'running' }), scan({ id: 3, status: 'paused' })];
    const { api, fixture, row } = open();
    const slow = new Subject<{ ok: boolean }>();
    api.pauseTask.mockReturnValue(slow);
    press(fixture, 'Jeda', row(9));
    press(fixture, 'Jeda', row(9));
    expect(api.pauseTask.mock.calls).toEqual([[9]]);
    scans = [scan({ id: 9, status: 'paused' }), scan({ id: 3, status: 'paused' })];
    slow.next({ ok: true });
    fixture.detectChanges();
    press(fixture, 'Lanjutkan', row(3));
    expect(api.startTask.mock.calls).toEqual([[3]]);
  });
});
