import { HttpErrorResponse } from '@angular/common/http';
import { TestBed } from '@angular/core/testing';
import { Router, provideRouter, withRouterConfig } from '@angular/router';
import { RouterTestingHarness } from '@angular/router/testing';
import { NEVER, Observable, Subject, of, throwError } from 'rxjs';
import { HavenApi, HealthResponse } from '../../api/haven-api';
import { AppStatus } from '../../core/app-status.service';
import { routes } from '../../app.routes';
import { activeScan, press, scan, site, textOf, type } from '../../testing';

describe('website pages', () => {
  let answer: Observable<unknown>;
  let createWebsiteScan: ReturnType<typeof vi.fn>;

  async function open(url: string, website: object, scans: object[], first: Observable<unknown> = of({ website: site(website), scans })) {
    answer = first;
    createWebsiteScan = vi.fn(() => of({ task: scan({ id: 20, status: 'running' }) }));
    const api = {
      getWebsite: () => answer,
      createWebsiteScan,
      health: () => NEVER,
      listFindings: () => of({ findings: [] }),
      activeScans: () => of({ limit: 2, scans: [activeScan({ id: 7, website_id: 2, website_name: 'Portal Desa', progress: { percent: 60, phase: 'Menguji' } })] }),
    };
    TestBed.configureTestingModule({
      providers: [
        provideRouter(routes, withRouterConfig({ paramsInheritanceStrategy: 'always' })),
        // Pages of later tasks ask for more; they get no answer here.
        { provide: HavenApi, useValue: new Proxy(api, { get: (o, k) => Reflect.get(o, k) ?? (() => NEVER) }) },
      ],
    });
    const harness = await RouterTestingHarness.create();
    await harness.navigateByUrl(url);
    const settle = async () => {
      await harness.fixture.whenStable();
      harness.detectChanges();
    };
    await settle();
    await settle();
    const el = harness.fixture.nativeElement as HTMLElement;
    return { harness, el, settle, text: () => textOf(el), url: () => TestBed.inject(Router).url };
  }

  it('opens the page that matters for the newest scan', async () => {
    const done = await open('/website/1', {}, [scan({ id: 9 }), scan({ id: 3, status: 'running' })]);
    expect(done.url()).toBe('/website/1/scan/9/temuan');
    TestBed.resetTestingModule();
    const busy = await open('/website/1', {}, [scan({ id: 9, status: 'running' })]);
    expect(busy.url()).toBe('/website/1/scan/9/progres');
  });

  it('invites to scan a website without scans', async () => {
    const { text, el } = await open('/website/1', {}, []);
    expect(text()).toContain('Belum ada hasil scan');
    const links = [...el.querySelectorAll('nav.side a')].map(textOf);
    expect(links).toEqual(['Riwayat scan', 'Atur website']);
  });

  it('asks for the address before the first scan', async () => {
    const { el, text } = await open('/website/1', { url: '' }, []);
    expect(text()).toContain('Isi alamat website dulu');
    expect(el.querySelector('main a[href="/website/1/atur"]')).not.toBeNull();
    expect([...el.querySelectorAll('main button')].map(textOf)).not.toContain('Mulai Scan');
  });

  it('shows counts next to the pages', async () => {
    const { el } = await open('/website/1/scan/3/ringkasan', {}, [
      scan({ progress: { findings_count: 4 }, pending_approvals: 2 }),
    ]);
    expect([...el.querySelectorAll('nav.side a')].map(textOf)).toEqual([
      'Ringkasan',
      'Progres',
      'Temuan 4',
      'Browser',
      'Lalu lintas',
      'Persetujuan 2',
      'Riwayat scan',
      'Atur website',
    ]);
  });

  it('stays on the same page when another scan is chosen', async () => {
    const { harness, el, settle, url } = await open('/website/2/scan/3/browser', { id: 2 }, [scan({ id: 3, website_id: 2 }), scan({ id: 2, website_id: 2 })]);
    press(harness.fixture, 'Scan #3', el.querySelector('app-topbar'));
    press(harness.fixture, 'Scan #2', el.querySelector('app-topbar .menu-list'));
    await settle();
    expect(url()).toBe('/website/2/scan/2/browser');
  });

  it('shows the website chosen in the top bar, however late the former one answers', async () => {
    const late = new Subject();
    const { harness, el, settle, url } = await open('/website/1/scan/3/ringkasan', {}, [], late);
    answer = of({ website: site({ id: 2, name: 'Portal Desa' }), scans: [scan({ id: 9, website_id: 2 }), scan({ id: 7, website_id: 2, title: 'Yang dipilih' })] });
    el.querySelector<HTMLButtonElement>('app-active-scans-menu .menu-trigger')!.click();
    harness.detectChanges();
    el.querySelector<HTMLButtonElement>('app-active-scans-menu .menu-list button')!.click();
    await settle();
    await settle();
    late.next({ website: site(), scans: [scan()] });
    await settle();
    expect(url()).toBe('/website/2/scan/7/ringkasan');
    expect([...el.querySelectorAll('.crumbs .crumb, .crumbs .menu-trigger')].map(textOf)).toEqual(['Beranda', 'Portal Desa', 'Scan #7']);
    expect(textOf(el.querySelector('main')!)).toContain('Yang dipilih');
  });

  it('refuses a scan of another website', async () => {
    const { text } = await open('/website/1/scan/3/temuan', {}, [scan({ id: 1 })]);
    expect(text()).toContain('Scan ini tidak ada di website ini');
  });

  it('says when a website does not exist', async () => {
    const { harness, settle, text } = await open('/website/1', {}, []);
    answer = throwError(() => new HttpErrorResponse({ status: 404 }));
    await harness.navigateByUrl('/website/8');
    await settle();
    expect(text()).toContain('Website ini tidak ada');
  });

  it('tells that the connection is lost and keeps the page', async () => {
    const { harness, el, settle, text } = await open('/website/1/scan/3/ringkasan', {}, [scan()]);
    answer = throwError(() => new HttpErrorResponse({ status: 0 }));
    press(harness.fixture, 'Scan ulang', el.querySelector('main'));
    press(harness.fixture, 'Mulai Scan', el.querySelector('dialog'));
    await settle();
    expect(text()).toContain('Koneksi ke HAVEN terputus');
    expect(text()).toContain('SP-Lapor');
  });

  it('does not offer a second scan while one is active', async () => {
    const { el } = await open('/website/1/scan/3/ringkasan', {}, [scan({ id: 5, status: 'running' }), scan()]);
    const again = [...el.querySelectorAll<HTMLButtonElement>('main button')].find((b) => textOf(b) === 'Scan ulang')!;
    expect(again.disabled).toBe(true);
  });

  describe('starting a scan', () => {
    async function dialog() {
      const page = await open('/website/1', {}, []);
      press(page.harness.fixture, 'Mulai Scan', page.el.querySelector('main'));
      return { ...page, box: () => page.el.querySelector('dialog') };
    }

    it('starts one OWASP scan, even when pressed twice, and opens its progress', async () => {
      const { harness, el, box, settle, url } = await dialog();
      const slow = new Subject();
      createWebsiteScan.mockReturnValue(slow);
      const start = [...box()!.querySelectorAll('button')].find((b) => textOf(b) === 'Mulai Scan')!;
      start.click();
      start.click();
      harness.detectChanges();
      expect(createWebsiteScan).toHaveBeenCalledTimes(1);
      const [id, sent] = createWebsiteScan.mock.calls[0];
      expect([id, sent.scan_type, sent.target_gate, sent.turbo_mode, sent.auto_start]).toEqual([1, 'web-owasp', true, false, true]);
      expect(sent.goal).toContain('OWASP');
      answer = of({ website: site(), scans: [scan({ id: 20, status: 'running' })] });
      slow.next({ task: scan({ id: 20, status: 'running' }) });
      await settle();
      expect([url(), el.querySelector('dialog')]).toEqual(['/website/1/scan/20/progres', null]);
    });

    it('marks a scan with its own goal as custom', async () => {
      const { harness, box } = await dialog();
      press(harness.fixture, 'Login & hak akses', box());
      type(harness.fixture, 'goal', 'Periksa ekspor laporan saja');
      press(harness.fixture, 'Mulai Scan', box());
      const sent = createWebsiteScan.mock.calls[0][1];
      expect([sent.scan_type, sent.goal]).toEqual(['custom', 'Periksa ekspor laporan saja']);
    });

    it('asks for an AI service before a scan that could only wait', async () => {
      const { harness, box } = await dialog();
      TestBed.inject(AppStatus).health.set({ llm_configured: false } as HealthResponse);
      harness.detectChanges();
      expect(textOf(box()!)).toContain('AI belum diatur');
      expect(box()!.querySelector('a')!.getAttribute('href')).toBe('/pengaturan?tab=ai');
      press(harness.fixture, 'Mulai Scan', box());
      expect(createWebsiteScan).not.toHaveBeenCalled();
    });

    it('shows why it could not start', async () => {
      const { harness, box, settle } = await dialog();
      createWebsiteScan.mockReturnValue(throwError(() => new HttpErrorResponse({ status: 400, error: { error: 'AI belum diatur.' } })));
      press(harness.fixture, 'Mulai Scan', box());
      await settle();
      expect(textOf(box()!)).toContain('AI belum diatur.');
    });
  });
});
