import { HttpErrorResponse } from '@angular/common/http';
import { DestroyRef, Injectable, computed, inject, signal } from '@angular/core';
import { Subscription } from 'rxjs';
import { HuntrApi, TaskRecord, WebsiteSummary } from '../api/huntr-api';
import { ActiveScans } from './active-scans';
import { LanguageService } from './language.service';
import { isActive, isChanging } from './scan-status';

const REFRESH_MS = 4000;

/** The website being looked at and its scans. One per `WebsiteShell`, shared by its pages. */
@Injectable()
export class WebsiteStore {
  private readonly api = inject(HuntrApi);
  private readonly activeScans = inject(ActiveScans);
  private readonly t = inject(LanguageService).t;

  readonly website = signal<WebsiteSummary | null>(null);
  /** Newest first. */
  readonly scans = signal<TaskRecord[]>([]);
  readonly state = signal<'memuat' | 'ada' | 'tidak-ada' | 'gagal'>('memuat');
  /** The last request failed; what is shown may be old. */
  readonly offline = signal(false);
  readonly loading = signal(false);
  /** Goes up whenever pages should load their data again. */
  readonly tick = signal(0);
  /** Whether the "start a scan" dialog is open. */
  readonly starting = signal(false);

  private readonly chosen = signal<number | null>(null);
  readonly scanId = computed(() => this.chosen() ?? this.scans()[0]?.id ?? null);
  /** Null when the chosen scan does not belong to this website. */
  readonly scan = computed(() => this.scans().find((s) => s.id === this.scanId()) ?? null);
  /** The newest scan started after the chosen one, which makes that one an old scan. */
  readonly newer = computed(() => this.scans().find((s) => s.id > (this.scanId() ?? s.id) && s.status !== 'open') ?? null);
  readonly busy = computed(() => this.scans().some(isActive));
  /** Why no scan of this website may start or go on now; empty when one may. The server decides. */
  readonly blocked = computed(() => {
    const t = this.t().scan;
    if (this.busy()) return t.waitForOther;
    if (!this.activeScans.full()) return '';
    const active = this.activeScans.active();
    return t.tooMany(active.length, active.map((s) => `${s.website_name} (${t.number(s.id)})`).join(', '));
  });

  private id = 0;
  private request?: Subscription;
  private timer?: ReturnType<typeof setTimeout>;

  constructor() {
    inject(DestroyRef).onDestroy(() => this.stop());
  }

  open(websiteId: number): void {
    this.id = websiteId;
    this.website.set(null);
    this.scans.set([]);
    this.chosen.set(null);
    this.offline.set(false);
    this.state.set('memuat');
    if (Number.isInteger(websiteId)) this.load();
    else {
      this.stop();
      this.state.set('tidak-ada');
    }
  }

  selectScan(id: number): void {
    this.chosen.set(id);
    // Probably started elsewhere a moment ago.
    if (this.state() === 'ada' && !this.scan()) this.load();
  }

  /** The scan was deleted; go on with the newest one left. */
  removed(id: number): void {
    if (this.chosen() === id) this.chosen.set(null);
    this.refresh();
  }

  /** After an action: the top bar shows its effect too. */
  refresh(): void {
    this.activeScans.refresh();
    this.load();
  }

  private load(): void {
    this.stop();
    this.loading.set(true);
    this.request = this.api.getWebsite(this.id).subscribe({
      next: ({ website, scans }) => {
        this.website.set(website);
        this.scans.set(scans);
        this.state.set('ada');
        this.offline.set(false);
        this.loading.set(false);
        this.tick.update((n) => n + 1);
        this.later();
      },
      error: (e: HttpErrorResponse) => {
        this.loading.set(false);
        if (e.status === 404) {
          this.website.set(null);
          this.scans.set([]);
          this.state.set('tidak-ada');
          return;
        }
        this.offline.set(true);
        if (!this.website()) this.state.set('gagal');
        this.later();
      },
    });
  }

  /** Ask again only while something can change by itself. */
  private later(): void {
    if (!this.scans().some(isChanging) && !this.offline() && !this.website()?.screenshot_pending) return;
    this.timer = setTimeout(() => (document.hidden ? this.later() : this.load()), REFRESH_MS);
  }

  private stop(): void {
    this.request?.unsubscribe();
    clearTimeout(this.timer);
  }
}
