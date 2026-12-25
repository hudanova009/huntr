import { DestroyRef, Signal, computed, effect, inject, signal, untracked } from '@angular/core';
import { Observable, Subscription } from 'rxjs';
import { WebsiteStore } from './website-store';

export interface PerScan<T> {
  /** Null until the chosen scan's own data has arrived. */
  readonly data: Signal<T | null>;
  /** The first load failed, so there is nothing to show. */
  readonly failed: Signal<boolean>;
  refresh(): void;
  /** Newer data that came as the answer to an action; ignored for another scan. */
  put(scanId: number, value: T): void;
}

/**
 * Data of the chosen scan, loaded again whenever the store says so. Data of
 * another scan is never returned, however late its answer arrives.
 */
export function perScan<T>(load: (scanId: number) => Observable<T>): PerScan<T> {
  const store = inject(WebsiteStore);
  const scanId = computed(() => store.scan()?.id ?? null);
  const held = signal<{ scan: number; value: T } | null>(null);
  const failedFor = signal<number | null>(null);
  const asked = signal(0);

  let running: { scan: number; request: Subscription } | null = null;
  let again = false;

  const start = (scan: number) => {
    again = false;
    const request = new Subscription();
    running = { scan, request };
    const done = () => {
      if (running?.request !== request) return;
      running = null;
      if (again) start(scan);
    };
    request.add(
      load(scan).subscribe({
        next: (value) => {
          held.set({ scan, value });
          failedFor.set(null);
        },
        error: () => {
          if (held()?.scan !== scan) failedFor.set(scan);
          done();
        },
        complete: done,
      }),
    );
  };

  effect(() => {
    const scan = scanId();
    store.tick();
    asked();
    untracked(() => {
      if (running && running.scan === scan) {
        again = true; // let a slow answer arrive instead of starting over forever
        return;
      }
      running?.request.unsubscribe();
      running = null;
      if (scan !== null) start(scan);
    });
  });
  inject(DestroyRef).onDestroy(() => running?.request.unsubscribe());

  return {
    data: computed(() => {
      const h = held();
      return h && h.scan === scanId() ? h.value : null;
    }),
    failed: computed(() => failedFor() !== null && failedFor() === scanId()),
    refresh: () => asked.update((n) => n + 1),
    put: (scan, value) => {
      if (scan === scanId()) held.set({ scan, value });
    },
  };
}
