import { Component, OnDestroy, OnInit, inject, signal } from '@angular/core';
import { RouterLink } from '@angular/router';
import { AptiScanApi, EngineEvent, HealthResponse } from '../../api/aptiscan-api';

@Component({
  selector: 'app-dashboard',
  imports: [RouterLink],
  templateUrl: './dashboard.html',
})
export class Dashboard implements OnInit, OnDestroy {
  private readonly api = inject(AptiScanApi);
  protected readonly health = signal<HealthResponse | null>(null);
  protected readonly liveEvents = signal<EngineEvent[]>([]);
  private source?: EventSource;

  ngOnInit(): void {
    this.refresh();
    if (typeof EventSource !== 'undefined') {
      this.source = new EventSource(this.api.eventsUrl());
      this.source.addEventListener('engine', (ev: MessageEvent) => {
        try {
          const parsed = JSON.parse(ev.data) as EngineEvent;
          this.liveEvents.update((prev) => [parsed, ...prev].slice(0, 40));
        } catch {
          // ignore malformed SSE frame
        }
      });
    }
  }

  ngOnDestroy(): void {
    this.source?.close();
  }

  protected refresh(): void {
    this.api.health().subscribe({
      next: (h) => this.health.set(h),
    });
  }
}
