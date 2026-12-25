import { DestroyRef, Injectable, computed, inject, signal } from '@angular/core';
import { Subscription } from 'rxjs';
import { ActiveScan, HuntrApi } from '../api/huntr-api';

const BUSY_MS = 5_000;
const IDLE_MS = 30_000;

/** What HUNTR works on now, for every page. Asks again by itself. */
@Injectable({ providedIn: 'root' })
export class ActiveScans {
  private readonly api = inject(HuntrApi);
  private readonly answer = signal<{ limit: number; scans: ActiveScan[] } | null>(null);

  /** False until HUNTR answers, and while it cannot be reached. */
  readonly known = computed(() => this.answer() !== null);
  /** Active scans, then finished ones whose fixes are still being prepared. */
  readonly scans = computed(() => this.answer()?.scans ?? []);
  readonly active = computed(() => this.scans().filter((s) => s.active));
  readonly limit = computed(() => this.answer()?.limit ?? 0);
  /** Whether no other scan may start now. */
  readonly full = computed(() => this.known() && this.active().length >= this.limit());

  private request?: Subscription;
  private timer?: ReturnType<typeof setTimeout>;

  constructor() {
    const shown = () => !document.hidden && this.refresh();
    document.addEventListener('visibilitychange', shown);
    inject(DestroyRef).onDestroy(() => {
      document.removeEventListener('visibilitychange', shown);
      this.stop();
    });
    this.refresh();
  }

  refresh(): void {
    this.stop();
    this.request = this.api.activeScans().subscribe({
      next: (answer) => {
        this.answer.set(answer);
        this.later(answer.scans.length ? BUSY_MS : IDLE_MS);
      },
      error: () => {
        this.answer.set(null);
        this.later(BUSY_MS);
      },
    });
  }

  /** A hidden tab asks again when it is shown. */
  private later(ms: number): void {
    this.timer = setTimeout(() => !document.hidden && this.refresh(), ms);
  }

  private stop(): void {
    this.request?.unsubscribe();
    clearTimeout(this.timer);
  }
}
