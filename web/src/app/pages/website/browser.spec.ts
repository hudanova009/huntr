import { HttpErrorResponse } from '@angular/common/http';
import { TestBed } from '@angular/core/testing';
import { Subject, of, throwError } from 'rxjs';
import { BrowserState, HavenApi } from '../../api/haven-api';
import { WebsiteStore } from '../../core/website-store';
import { press, scan, site, textOf, type } from '../../testing';
import { Browser } from './browser';

const state = (over: Partial<BrowserState> = {}): BrowserState => ({
  active: true,
  url: 'http://127.0.0.1:3000/login',
  title: 'Login',
  takeover: false,
  headed: false,
  actions: [],
  network: [],
  screenshot_b64: 'QUFB',
  ...over,
});

describe('Browser', () => {
  let api: Record<string, ReturnType<typeof vi.fn>>;

  beforeEach(() => {
    vi.useFakeTimers();
    api = {
      activeScans: vi.fn(() => of()),
      getWebsite: vi.fn(() => of({ website: site(), scans: [scan({ id: 3 }), scan({ id: 2 })] })),
      getBrowserState: vi.fn((id: number) => of(state({ title: `scan ${id}` }))),
      browserInteract: vi.fn(() => of(state())),
      browserNavigate: vi.fn(() => of(state())),
      browserTakeover: vi.fn(() => of(state({ takeover: true }))),
      browserSetHeaded: vi.fn(() => of(state({ headed: true }))),
    };
    TestBed.configureTestingModule({ providers: [WebsiteStore, { provide: HavenApi, useValue: api }] });
  });
  afterEach(() => vi.useRealTimers());

  function open() {
    const store = TestBed.inject(WebsiteStore);
    store.open(1);
    store.selectScan(3);
    const fixture = TestBed.createComponent(Browser);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const picture = () => el.querySelector<HTMLImageElement>('.screen img');
    return { store, fixture, el, picture, text: () => textOf(el) };
  }

  it('turns a click on the picture into a click on the page', () => {
    const { picture } = open();
    const img = picture()!;
    img.getBoundingClientRect = () => ({ left: 100, top: 50, width: 640, height: 400 }) as DOMRect;
    img.dispatchEvent(new MouseEvent('click', { clientX: 420, clientY: 250, bubbles: true }));
    expect(api['browserInteract'].mock.calls).toEqual([[3, { kind: 'click', x: 640, y: 400 }]]);
  });

  it('says in plain words who did what', () => {
    const at = '2026-12-25T00:00:00Z';
    const actions = [
      { action: 'human_click', detail: '(10, 20)', at },
      { action: 'human_nav', detail: 'Back', at },
      { action: 'fill', detail: 'e4 = budi', at },
      { action: 'baru', detail: 'x', at },
      { action: 'human_takeover', detail: '', at },
      { action: 'window_open', detail: '', at },
    ];
    api['getBrowserState'].mockReturnValue(of(state({ actions })));
    const { el } = open();
    expect([...el.querySelectorAll('.did li')].map(textOf)).toEqual(['Anda mengeklik (10, 20)', 'Anda membuka: Mundur', 'AI mengisi e4 = budi', 'baru x', 'Anda mengambil alih browser', 'Jendela Chrome dibuka']);
  });

  it('never shows the picture of a scan that was left', () => {
    const slow = new Subject<BrowserState>();
    api['browserInteract'].mockReturnValue(slow);
    const { store, fixture, text, picture } = open();
    press(fixture, 'Muat ulang halaman');
    store.selectScan(2);
    fixture.detectChanges();
    slow.next(state({ title: 'milik scan 3', screenshot_b64: 'MwMw' }));
    slow.complete();
    fixture.detectChanges();
    expect(text()).toContain('scan 2');
    expect(text()).not.toContain('milik scan 3');
    expect(picture()!.src).not.toContain('MwMw');
  });

  it('updates the picture only while the browser is open and the page is shown', () => {
    const { fixture } = open();
    const calls = () => api['getBrowserState'].mock.calls.length;
    vi.advanceTimersByTime(1800);
    fixture.detectChanges();
    vi.advanceTimersByTime(1800);
    fixture.detectChanges();
    expect(calls()).toBe(3);
    api['getBrowserState'].mockReturnValue(of(state({ active: false })));
    vi.advanceTimersByTime(1800);
    fixture.detectChanges();
    vi.advanceTimersByTime(18000);
    fixture.detectChanges();
    expect(calls()).toBe(4);
  });

  it('stops updating when the page is closed', () => {
    const { fixture } = open();
    fixture.destroy();
    vi.advanceTimersByTime(18000);
    expect(api['getBrowserState']).toHaveBeenCalledTimes(1);
  });

  it('sends everything typed quickly, in order', () => {
    const slow = new Subject<BrowserState>();
    api['browserInteract'].mockReturnValueOnce(slow);
    const { el } = open();
    const screen = el.querySelector('.screen')!;
    for (const key of ['a', 'b', 'c', 'Enter', 'd']) screen.dispatchEvent(new KeyboardEvent('keydown', { key }));
    expect(api['browserInteract'].mock.calls.map((c) => c[1])).toEqual([{ kind: 'type', text: 'a' }]);
    slow.next(state());
    slow.complete();
    expect(api['browserInteract'].mock.calls.slice(1).map((c) => c[1])).toEqual([
      { kind: 'type', text: 'bc' },
      { kind: 'key', key: 'Enter' },
      { kind: 'type', text: 'd' },
    ]);
  });

  it('leaves Tab and shortcuts to the page itself', () => {
    const { el } = open();
    const screen = el.querySelector('.screen')!;
    screen.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab' }));
    screen.dispatchEvent(new KeyboardEvent('keydown', { key: 'r', ctrlKey: true }));
    expect(api['browserInteract']).not.toHaveBeenCalled();
  });

  it('opens an address and says why it could not', () => {
    api['getBrowserState'].mockReturnValue(of(state({ active: false, url: '', screenshot_b64: '' })));
    api['browserNavigate'].mockReturnValue(throwError(() => new HttpErrorResponse({ status: 400, error: { error: 'Di luar lingkup.' } })));
    const { fixture, text } = open();
    expect(text()).toContain('Browser belum dibuka');
    type(fixture, 'address', 'http://lain.test/');
    press(fixture, 'Buka');
    expect(api['browserNavigate'].mock.calls).toEqual([[3, 'http://lain.test/']]);
    expect(text()).toContain('Di luar lingkup.');
  });

  it('keeps what is being typed in the address while the picture updates', () => {
    const { fixture, el } = open();
    type(fixture, 'address', 'http://127.0.0.1:3000/baru');
    vi.advanceTimersByTime(1800);
    fixture.detectChanges();
    expect(el.querySelector<HTMLInputElement>('[name="address"]')!.value).toBe('http://127.0.0.1:3000/baru');
  });

  it('keeps a typed address when a click on the same page finishes', () => {
    const slow = new Subject<BrowserState>();
    api['browserInteract'].mockReturnValue(slow);
    const { fixture, el } = open();
    press(fixture, 'Muat ulang halaman');
    type(fixture, 'address', 'http://127.0.0.1:3000/baru');
    slow.next(state());
    slow.complete();
    fixture.detectChanges();
    expect(el.querySelector<HTMLInputElement>('[name="address"]')!.value).toBe('http://127.0.0.1:3000/baru');
  });

  it('takes over from the AI and gives back', () => {
    const { fixture, text } = open();
    press(fixture, 'Ambil alih');
    expect(api['browserTakeover'].mock.calls).toEqual([[3, true]]);
    expect(text()).toContain('Anda yang mengendalikan');
    press(fixture, 'Kembalikan ke AI');
    expect(api['browserTakeover'].mock.calls[1]).toEqual([3, false]);
  });
});
