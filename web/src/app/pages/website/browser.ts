import { ChangeDetectionStrategy, Component, computed, effect, inject, signal, untracked } from '@angular/core';
import { Observable, tap } from 'rxjs';
import { BrowserState, HuntrApi } from '../../api/huntr-api';
import { errorText } from '../../core/http-error.interceptor';
import { LanguageService } from '../../core/language.service';
import { PerScan, perScan } from '../../core/per-scan';
import { WebsiteStore } from '../../core/website-store';
import { fieldText } from '../../ui/code-source-form';
import { Icon } from '../../ui/icon';

type Action = Parameters<HuntrApi['browserInteract']>[1];

const FRAME_MS = 1800;
/** Size of the AI's browser window, set by the browser agent. */
const PAGE = { width: 1280, height: 800 };
const KEYS = ['Enter', 'Backspace', 'Escape', 'ArrowUp', 'ArrowDown'];

/** The browser the AI uses; a person can look along, click along or take over. */
@Component({
  selector: 'app-browser',
  imports: [Icon],
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: './browser.html',
  styleUrl: './browser.css',
})
export class Browser {
  protected readonly store = inject(WebsiteStore);
  private readonly api = inject(HuntrApi);
  protected readonly t = inject(LanguageService).t;
  protected readonly text = fieldText;

  protected readonly page: PerScan<BrowserState> = perScan((id) => this.api.getBrowserState(id, this.open()));
  protected readonly state = computed(() => this.page.data());
  protected readonly open = computed(() => !!this.state()?.active);

  /** Null while the address of the page itself is shown. */
  private readonly typedAddress = signal<string | null>(null);
  protected readonly address = computed(() => {
    const url = this.state()?.url;
    return this.typedAddress() ?? (url && url !== 'about:blank' ? url : (this.store.website()?.url ?? ''));
  });
  protected readonly toType = signal('');
  protected readonly busy = signal(false);
  protected readonly error = signal('');
  protected readonly marker = signal<{ x: number; y: number } | null>(null);

  /** What was done while the previous action still ran. */
  private queue: Action[] = [];
  private turn = 0;

  constructor() {
    const scanId = computed(() => this.store.scan()?.id);
    effect(() => {
      scanId();
      untracked(() => {
        this.turn++;
        this.queue = [];
        this.busy.set(false);
        this.error.set('');
        this.typedAddress.set(null);
      });
    });
    effect((onCleanup) => {
      if (!this.open()) return;
      const timer = setInterval(() => {
        if (!this.busy() && !document.hidden) this.page.refresh();
      }, FRAME_MS);
      onCleanup(() => clearInterval(timer));
    });
  }

  protected editAddress(event: Event): void {
    this.typedAddress.set(fieldText(event));
  }

  protected go(): void {
    const url = this.address().trim();
    if (!url || this.busy()) return;
    this.run((id) => this.api.browserNavigate(id, url).pipe(tap(() => this.typedAddress.set(null))));
  }

  protected takeover(): void {
    this.run((id) => this.api.browserTakeover(id, !this.state()?.takeover));
  }

  protected realWindow(): void {
    this.run((id) => this.api.browserSetHeaded(id, !this.state()?.headed));
  }

  protected click(event: MouseEvent): void {
    const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
    if (!box.width || !box.height) return;
    const x = (event.clientX - box.left) / box.width;
    const y = (event.clientY - box.top) / box.height;
    this.marker.set({ x: x * 100, y: y * 100 });
    setTimeout(() => this.marker.set(null), 650);
    this.act({ kind: 'click', x: Math.round(x * PAGE.width), y: Math.round(y * PAGE.height) });
  }

  protected wheel(event: WheelEvent): void {
    event.preventDefault();
    if (!this.busy()) this.act({ kind: 'scroll', delta_y: event.deltaY > 0 ? 320 : -320 });
  }

  protected keydown(event: KeyboardEvent): void {
    if (!this.open() || event.ctrlKey || event.metaKey || event.altKey) return;
    if (event.key.length === 1) this.act({ kind: 'type', text: event.key });
    else if (KEYS.includes(event.key)) this.act({ kind: 'key', key: event.key });
    else return;
    event.preventDefault();
  }

  protected sendText(): void {
    if (this.toType()) this.act({ kind: 'type', text: this.toType() });
    this.toType.set('');
  }

  protected act(action: Action): void {
    const last = this.queue.at(-1);
    if (action.kind === 'type' && last?.kind === 'type') last.text = `${last.text}${action.text}`;
    else this.queue.push({ ...action });
    this.next();
  }

  private next(): void {
    if (this.busy()) return;
    const action = this.queue.shift();
    if (action) this.run((id) => this.api.browserInteract(id, action));
  }

  private run(send: (scanId: number) => Observable<BrowserState>): void {
    const scan = this.store.scan()!.id;
    const turn = this.turn;
    const before = this.state()?.url;
    this.busy.set(true);
    this.error.set('');
    send(scan).subscribe({
      next: (state) => {
        this.page.put(scan, state);
        if (turn === this.turn && state.url !== before) this.typedAddress.set(null);
      },
      error: (e) => {
        if (turn !== this.turn) return;
        this.queue = [];
        this.busy.set(false);
        this.error.set(errorText(this.t(), e));
      },
      complete: () => {
        if (turn !== this.turn) return;
        this.busy.set(false);
        this.next();
      },
    });
  }

  /** Who did what; an action this page does not know keeps its own name. */
  protected did(action: string): string {
    return this.t().browser.did[action as 'click'] ?? action;
  }

  protected detail({ action, detail }: BrowserState['actions'][number]): string {
    const { back, forward, reload } = this.t().browser;
    return (action === 'human_nav' && { Back: back, Forward: forward, Reload: reload }[detail]) || detail;
  }
}
