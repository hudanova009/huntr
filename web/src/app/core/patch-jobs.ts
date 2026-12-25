import { Injectable, inject, signal } from '@angular/core';
import { HavenApi } from '../api/haven-api';
import { errorText } from './http-error.interceptor';
import { LanguageService } from './language.service';

/**
 * Fixes being prepared. This can take minutes, so it outlives the page that
 * asked for it. Reloading the browser tab still stops it.
 */
@Injectable({ providedIn: 'root' })
export class PatchJobs {
  private readonly api = inject(HavenApi);
  private readonly t = inject(LanguageService).t;
  private readonly running = signal<ReadonlySet<number>>(new Set());
  private readonly errors = signal<Readonly<Record<number, string>>>({});

  /** Goes up whenever a fix is ready. */
  readonly finished = signal(0);

  busy(findingId: number): boolean {
    return this.running().has(findingId);
  }

  error(findingId: number): string {
    return this.errors()[findingId] ?? '';
  }

  start(findingId: number): void {
    if (this.busy(findingId)) return;
    this.running.update((s) => new Set(s).add(findingId));
    this.errors.update((e) => ({ ...e, [findingId]: '' }));
    const stop = () => this.running.update((s) => new Set([...s].filter((id) => id !== findingId)));
    this.api.generateFindingPatch(findingId).subscribe({
      next: () => {
        stop();
        this.finished.update((n) => n + 1);
      },
      error: (e) => {
        stop();
        this.errors.update((all) => ({ ...all, [findingId]: errorText(this.t(), e) }));
      },
    });
  }
}
