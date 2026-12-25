import { Injectable, inject, signal } from '@angular/core';
import { HuntrApi, HealthResponse } from '../api/huntr-api';

/** What the server says about itself; null until it answers. */
@Injectable({ providedIn: 'root' })
export class AppStatus {
  private readonly api = inject(HuntrApi);
  readonly health = signal<HealthResponse | null>(null);

  refresh(): void {
    this.api.health().subscribe({
      next: (h) => this.health.set(h),
      error: () => this.health.set(null),
    });
  }
}
