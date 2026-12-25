import { ChangeDetectionStrategy, Component, inject, signal } from '@angular/core';
import { HavenApi } from '../../api/haven-api';
import { ActiveScans } from '../../core/active-scans';
import { LanguageService } from '../../core/language.service';
import { Icon } from '../../ui/icon';

/** How many scans may run at the same time. */
@Component({
  selector: 'app-scan-limit',
  imports: [Icon],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <section class="card">
      <h2 id="scan-limit">{{ t().config.scanLimit.title }}</h2>
      <div class="row">
        <div class="segmented" role="group" aria-labelledby="scan-limit">
          @for (n of [1, 2, 3, 4]; track n) {
            <button type="button" [class.active]="limit() === n" [attr.aria-pressed]="limit() === n" [disabled]="saving()" (click)="save(n)">{{ n }}</button>
          }
        </div>
        @if (saved()) {
          <span class="done" role="status"><app-icon name="check" [size]="15" /> {{ t().settings.saved }}</span>
        }
      </div>
      <p class="hint-text">{{ t().config.scanLimit.hint }}</p>
    </section>
  `,
  styles: `
    .card {
      margin-top: 1.1rem;
    }
    .hint-text {
      margin: 0.8rem 0 0;
    }
    .done {
      display: inline-flex;
      gap: 0.35rem;
      align-items: center;
      color: var(--ok);
      font-size: 0.86rem;
      font-weight: 600;
    }
  `,
})
export class ScanLimit {
  private readonly api = inject(HavenApi);
  private readonly activeScans = inject(ActiveScans);
  protected readonly t = inject(LanguageService).t;
  protected readonly limit = signal<number | null>(null);
  protected readonly saving = signal(false);
  protected readonly saved = signal(false);

  constructor() {
    this.api.getScanLimit().subscribe({
      next: ({ limit }) => this.limit.set(limit),
      error: () => undefined, // shown as a notification
    });
  }

  protected save(n: number): void {
    this.saving.set(true);
    this.saved.set(false);
    this.api.setScanLimit(n).subscribe({
      next: ({ limit }) => {
        this.saving.set(false);
        this.saved.set(true);
        this.limit.set(limit);
        this.activeScans.refresh();
      },
      error: () => this.saving.set(false),
    });
  }
}
