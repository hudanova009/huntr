import { HttpErrorResponse } from '@angular/common/http';
import { Component } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { Router, provideRouter } from '@angular/router';
import { Observable, of, throwError } from 'rxjs';
import { HavenApi } from '../api/haven-api';
import { LanguageService } from '../core/language.service';
import { activeScan, press, textOf } from '../testing';
import { ActiveScansMenu } from './active-scans-menu';

@Component({ template: '' })
class Blank {}

describe('ActiveScansMenu', () => {
  async function render(answer: Observable<unknown>, url = '/') {
    localStorage.clear();
    TestBed.configureTestingModule({
      providers: [
        provideRouter([{ path: '**', component: Blank }]),
        { provide: HavenApi, useValue: { activeScans: () => answer, setLanguage: () => of({}) } },
      ],
    });
    const router = TestBed.inject(Router);
    await router.navigateByUrl(url);
    const fixture = TestBed.createComponent(ActiveScansMenu);
    await fixture.whenStable();
    const el = fixture.nativeElement as HTMLElement;
    const trigger = el.querySelector<HTMLButtonElement>('.menu-trigger')!;
    const show = async () => {
      trigger.click();
      await fixture.whenStable();
    };
    const rows = () => [...el.querySelectorAll('.menu-list button')].map(textOf);
    return { fixture, el, trigger, router, show, rows };
  }
  const three = of({
    limit: 2,
    scans: [
      activeScan({ id: 7, website_id: 2, website_name: 'Portal Desa', progress: { percent: 60, phase: 'Menguji (3/5 tugas)' }, pending_approvals: 1 }),
      activeScan({ id: 3, status: 'achieved', verification_status: 'running', progress: { percent: 99, phase: 'Memverifikasi temuan lewat browser' } }),
      activeScan({
        id: 5,
        website_id: 4,
        website_name: 'Arsip',
        active: false,
        status: 'achieved',
        verification_status: 'done',
        progress: { percent: 100, phase: 'Selesai' },
        fixes: { total: 5, ready: 2, failed: 0, pending: 3, retesting: 0 },
      }),
    ],
  });

  it('counts the active scans and lists everything that works', async () => {
    const { el, trigger, show, rows } = await render(three);
    expect([textOf(trigger), trigger.getAttribute('aria-label')]).toEqual(['Scan aktif: 2', 'Scan aktif: 2']);
    await show();
    expect(rows()).toEqual([
      'Portal Desa 60% Scan #7 · Menguji (3/5 tugas) Menunggu persetujuan Anda',
      'SP-Lapor 99% Scan #3 · Memverifikasi temuan lewat browser',
      'Arsip 40% Scan #5 · Menyiapkan perbaikan 2 dari 5',
    ]);
    expect([...el.querySelectorAll<HTMLElement>('.progress-fill')].map((f) => f.style.width)).toEqual(['60%', '99%', '40%']);
  });

  it('keeps the scan page that is open', async () => {
    const { fixture, router, show, el } = await render(three, '/website/1/scan/3/temuan');
    await show();
    press(fixture, 'Portal Desa 60% Scan #7 · Menguji (3/5 tugas) Menunggu persetujuan Anda', el.querySelector('.menu-list'));
    await fixture.whenStable();
    expect([router.url, el.querySelector('.menu-list')]).toEqual(['/website/2/scan/7/temuan', null]);
  });

  it.each(['/', '/pengaturan?tab=ai', '/website/1/riwayat'])('opens the page that matters most from %s', async (from) => {
    const { fixture, el, router, show } = await render(three, from);
    const choose = async (row: number) => {
      await show();
      el.querySelectorAll<HTMLButtonElement>('.menu-list button')[row].click();
      await fixture.whenStable();
      return router.url;
    };
    expect(await choose(0)).toBe('/website/2/scan/7/progres');
    await router.navigateByUrl(from);
    expect(await choose(2)).toBe('/website/4/scan/5/temuan');
  });

  it('says that nothing runs', async () => {
    const { el, trigger, show } = await render(of({ limit: 2, scans: [] }));
    expect(textOf(trigger)).toBe('Scan aktif: 0');
    await show();
    expect(textOf(el.querySelector('.menu-list')!)).toBe('Tidak ada scan yang berjalan.');
  });

  it('does not claim that nothing runs when HAVEN cannot be reached', async () => {
    const { el, trigger, show } = await render(throwError(() => new HttpErrorResponse({ status: 0 })));
    expect(textOf(trigger)).toBe('Scan aktif: –');
    await show();
    expect(textOf(el.querySelector('.menu-list')!)).toBe('HAVEN belum menjawab.');
  });

  it('speaks English', async () => {
    const { fixture, trigger, show, rows } = await render(three);
    TestBed.inject(LanguageService).use('en').subscribe();
    await fixture.whenStable();
    expect(textOf(trigger)).toBe('Active scans: 2');
    await show();
    expect(rows()[2]).toContain('Preparing fixes: 2 of 5');
    localStorage.clear();
  });
});
