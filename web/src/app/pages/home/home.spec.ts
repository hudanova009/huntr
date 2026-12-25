import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { NEVER, Observable, of, throwError } from 'rxjs';
import { HuntrApi, WebsiteSummary } from '../../api/huntr-api';
import { NO_FINDINGS, scan, site } from '../../testing';
import { ConfirmService, Question } from '../../ui/confirm';
import { Home } from './home';

describe('Home', () => {
  let answer: Observable<{ websites: WebsiteSummary[] }>;
  let api: Record<'listWebsites' | 'captureScreenshot' | 'deleteWebsite', ReturnType<typeof vi.fn>>;
  let yes: boolean;
  let ask: ReturnType<typeof vi.fn>;

  beforeEach(() => localStorage.clear());
  afterEach(() => vi.useRealTimers());

  function render(first: Observable<{ websites: WebsiteSummary[] }>) {
    answer = first;
    api = { listWebsites: vi.fn(() => answer), captureScreenshot: vi.fn(() => of(null)), deleteWebsite: vi.fn(() => of({ ok: true })) };
    yes = true;
    ask = vi.fn(async (_q: Question) => yes);
    TestBed.configureTestingModule({
      providers: [
        provideRouter([]),
        { provide: ConfirmService, useValue: { ask } },
        {
          provide: HuntrApi,
          useValue: { ...api, health: () => NEVER, activeScans: () => NEVER, screenshotUrl: (w: WebsiteSummary) => `/gambar/${w.id}?v=${w.screenshot_at}` },
        },
      ],
    });
    const fixture = TestBed.createComponent(Home);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const press = (text: string) => {
      [...el.querySelectorAll<HTMLElement>('button')].find((b) => (b.textContent!.trim() || b.ariaLabel) === text)!.click();
      fixture.detectChanges();
    };
    return { fixture, el, press, text: () => el.textContent!.replace(/\s+/g, ' ') };
  }
  const sites = (...websites: WebsiteSummary[]) => of({ websites });

  it('invites to add the first website', () => {
    const { text, el } = render(sites());
    expect(text()).toContain('Belum ada website');
    expect([...el.querySelectorAll('button')].some((b) => b.textContent!.includes('Tambah Website'))).toBe(true);
  });

  it('remembers how the websites are shown', () => {
    const first = render(sites(site()));
    expect(first.el.querySelector('.cards.besar')).not.toBeNull();
    first.press('Kecil');
    expect([first.el.querySelector('.cards.kecil') !== null, localStorage.getItem('haven_tampilan_website')]).toEqual([true, 'kecil']);
    TestBed.resetTestingModule();
    expect(render(sites(site())).el.querySelector('.cards.kecil')).not.toBeNull();
    TestBed.resetTestingModule();
    localStorage.setItem('haven_tampilan_website', 'aneh');
    expect(render(sites(site())).el.querySelector('.cards.besar')).not.toBeNull();
  });

  it('tells how each website is doing, in every view', () => {
    const list = sites(
      site({ last_scan: scan({ status: 'running', progress: { percent: 60 }, pending_approvals: 1 }), scan_count: 1 }),
      site({ id: 2, name: 'B', last_scan: scan({}), scan_count: 1, open_findings: { ...NO_FINDINGS, High: 1, Low: 3 } }),
      site({ id: 3, name: 'C' }),
    );
    const { text, press, el } = render(list);
    for (const view of ['Besar', 'Kecil', 'Detail']) {
      press(view);
      for (const wanted of ['Berjalan', '60%', 'Menunggu persetujuan Anda', 'Belum pernah discan', '127.0.0.1:3000']) {
        expect(text(), view).toContain(wanted);
      }
      if (view !== 'Detail') expect(text()).toContain('4 temuan terbuka');
      expect(el.querySelector('a[href="/website/2"]')?.textContent).toContain('B');
    }
    expect(text()).toContain('1 Tinggi');
    expect(text()).toContain('3 Rendah');
  });

  it('explains a missing picture and takes a new one', () => {
    const { text, press } = render(
      sites(
        site({ screenshot_pending: true }),
        site({ id: 2, screenshot_error: 'Website terlalu lama menjawab.' }),
        site({ id: 3 }),
        site({ id: 4, url: '' }),
      ),
    );
    expect(text()).toContain('Mengambil gambar…');
    expect(text()).toContain('Website terlalu lama menjawab.');
    expect(text()).toContain('Alamat belum diisi');
    press('Ambil ulang');
    press('Ambil gambar');
    expect(api.captureScreenshot.mock.calls).toEqual([[2], [3]]);
  });

  it('leads to the address when the picture failed', () => {
    const { el } = render(sites(site({ screenshot_error: 'Tidak ada jawaban di http://a.id:3000/.' }), site({ id: 2 })));
    const links = [...el.querySelectorAll('.shot a')].map((a) => [a.textContent?.trim(), a.getAttribute('href')]);
    expect(links).toEqual([['Atur website', '/website/1/atur']]);
  });

  it('edits and deletes every website, in every view', async () => {
    const { el, press, fixture } = render(sites(site(), site({ id: 2, name: 'B' })));
    for (const view of ['Besar', 'Kecil', 'Detail']) {
      press(view);
      const edits = [...el.querySelectorAll('main a')].filter((a) => a.ariaLabel?.startsWith('Edit'));
      expect(edits.map((a) => [a.ariaLabel, a.getAttribute('href')]), view).toEqual([
        ['Edit SP-Lapor', '/website/1/atur'],
        ['Edit B', '/website/2/atur'],
      ]);
      press('Hapus B');
      await fixture.whenStable();
    }
    expect(api.deleteWebsite.mock.calls).toEqual([[2], [2], [2]]);
  });

  it('deletes a website only after a yes that knows what is lost', async () => {
    const { press, fixture, text } = render(
      sites(site({ scan_count: 2, last_scan: scan({ status: 'running' }), open_findings: { ...NO_FINDINGS, High: 3, Medium: 1 } })),
    );
    yes = false;
    press('Hapus SP-Lapor');
    await fixture.whenStable();
    const { title, message, danger } = ask.mock.calls[0][0] as Question;
    expect([title, danger]).toEqual(['Hapus SP-Lapor?', true]);
    for (const wanted of ['2 scan', '4 temuan terbuka', 'tidak bisa dikembalikan', 'sedang berjalan', 'File proyek Anda tidak disentuh']) {
      expect(message).toContain(wanted);
    }
    expect(api.deleteWebsite).not.toHaveBeenCalled();
    yes = true;
    answer = sites();
    press('Hapus SP-Lapor');
    await vi.waitFor(() => {
      fixture.detectChanges();
      expect(text()).toContain('Belum ada website');
    });
    expect(api.deleteWebsite.mock.calls).toEqual([[1]]);
  });

  it('says so when an empty website is deleted', async () => {
    const { press, fixture } = render(sites(site()));
    press('Hapus SP-Lapor');
    await fixture.whenStable();
    const { message } = ask.mock.calls[0][0] as Question;
    expect(message).toContain('belum pernah discan');
    expect(message).not.toContain('0 scan');
  });

  it('shows the picture of the moment it was taken', () => {
    const { el } = render(sites(site({ has_screenshot: true, screenshot_at: 'kemarin' })));
    expect(el.querySelector('main img')?.getAttribute('src')).toBe('/gambar/1?v=kemarin');
  });

  it('keeps itself up to date only while something is happening', () => {
    vi.useFakeTimers();
    const { fixture } = render(sites(site({ screenshot_pending: true })));
    vi.advanceTimersByTime(4900);
    expect(api.listWebsites).toHaveBeenCalledTimes(1);
    answer = sites(site({ last_scan: scan({ status: 'running' }) }));
    vi.advanceTimersByTime(200);
    expect(api.listWebsites).toHaveBeenCalledTimes(2);
    answer = sites(site({ last_scan: scan({}) }));
    vi.advanceTimersByTime(5000);
    expect(api.listWebsites).toHaveBeenCalledTimes(3);
    vi.advanceTimersByTime(20000);
    expect(api.listWebsites).toHaveBeenCalledTimes(3);
    fixture.destroy();
  });

  it('stops asking after leaving the page', () => {
    vi.useFakeTimers();
    const { fixture } = render(sites(site({ screenshot_pending: true })));
    fixture.destroy();
    vi.advanceTimersByTime(20000);
    expect(api.listWebsites).toHaveBeenCalledTimes(1);
  });

  it('offers to try again when HUNTR cannot be reached at first', () => {
    const { text, press } = render(throwError(() => new Error('mati')));
    expect(text()).toContain('HUNTR tidak bisa dihubungi');
    answer = sites(site());
    press('Coba lagi');
    expect(text()).toContain('SP-Lapor');
  });

  it('keeps the cards when a later update fails, and recovers', () => {
    vi.useFakeTimers();
    const { text, fixture } = render(sites(site({ screenshot_pending: true })));
    answer = throwError(() => new Error('mati'));
    vi.advanceTimersByTime(5000);
    fixture.detectChanges();
    expect(text()).toContain('SP-Lapor');
    expect(text()).toContain('HUNTR tidak bisa dihubungi');
    answer = sites(site());
    vi.advanceTimersByTime(5000);
    fixture.detectChanges();
    expect(text()).not.toContain('HUNTR tidak bisa dihubungi');
  });
});
