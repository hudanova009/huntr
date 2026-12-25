import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { NEVER, Observable, of, throwError } from 'rxjs';
import { HavenApi, WebsiteSummary } from '../../api/haven-api';
import { Home } from './home';

const NONE = { Critical: 0, High: 0, Medium: 0, Low: 0, Info: 0 };

export function site(over: object = {}): WebsiteSummary {
  return {
    id: 1,
    name: 'SP-Lapor',
    url: 'http://127.0.0.1:3000/',
    extra_scope: [],
    has_screenshot: false,
    screenshot_at: null,
    screenshot_pending: false,
    screenshot_error: '',
    created_at: '2026-12-25T00:00:00Z',
    updated_at: '2026-12-25T00:00:00Z',
    scan_count: 0,
    last_scan: null,
    open_findings: NONE,
    code_source: { configured: false, kind: 'none', root: '' },
    ...over,
  };
}
const scan = (over: object) => ({ id: 3, title: 'Scan', status: 'achieved', updated_at: '2026-12-25T00:00:00Z', ...over });

describe('Home', () => {
  let answer: Observable<{ websites: WebsiteSummary[] }>;
  let api: { listWebsites: ReturnType<typeof vi.fn>; captureScreenshot: ReturnType<typeof vi.fn> };

  beforeEach(() => localStorage.clear());
  afterEach(() => vi.useRealTimers());

  function render(first: Observable<{ websites: WebsiteSummary[] }>) {
    answer = first;
    api = { listWebsites: vi.fn(() => answer), captureScreenshot: vi.fn(() => of(null)) };
    TestBed.configureTestingModule({
      providers: [
        provideRouter([]),
        {
          provide: HavenApi,
          useValue: { ...api, health: () => NEVER, screenshotUrl: (w: WebsiteSummary) => `/gambar/${w.id}?v=${w.screenshot_at}` },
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
      site({ last_scan: scan({ status: 'running', progress: { percent: 60, phase: 'Menguji' }, pending_approvals: 1 }), scan_count: 1 }),
      site({ id: 2, name: 'B', last_scan: scan({}), scan_count: 1, open_findings: { ...NONE, High: 1, Low: 3 } }),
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

  it('shows the picture of the moment it was taken', () => {
    const { el } = render(sites(site({ has_screenshot: true, screenshot_at: 'kemarin' })));
    expect(el.querySelector('img')?.getAttribute('src')).toBe('/gambar/1?v=kemarin');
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

  it('offers to try again when HAVEN cannot be reached at first', () => {
    const { text, press } = render(throwError(() => new Error('mati')));
    expect(text()).toContain('HAVEN tidak bisa dihubungi');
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
    expect(text()).toContain('HAVEN tidak bisa dihubungi');
    answer = sites(site());
    vi.advanceTimersByTime(5000);
    fixture.detectChanges();
    expect(text()).not.toContain('HAVEN tidak bisa dihubungi');
  });
});
