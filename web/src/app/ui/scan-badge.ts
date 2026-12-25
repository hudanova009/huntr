import { ChangeDetectionStrategy, Component, computed, inject, input } from '@angular/core';
import { TaskRecord } from '../api/haven-api';
import { LanguageService } from '../core/language.service';
import { isActive, statusLabel } from '../core/scan-status';

/** Status of a scan as a colored dot and a word. */
@Component({
  selector: 'app-scan-badge',
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `<span class="dot {{ tone() }}"></span>{{ label() }}`,
  styles: `
    :host {
      display: inline-flex;
      align-items: center;
      gap: 0.45rem;
      font-weight: 600;
      white-space: nowrap;
    }
    .dot {
      width: 8px;
      height: 8px;
      border-radius: 50%;
      background: var(--muted);
    }
    .dot.active {
      background: #6366f1;
      animation: pulse 1.6s ease-in-out infinite;
    }
    .dot.ok {
      background: #22c55e;
    }
    .dot.warn {
      background: #f59e0b;
    }
    .dot.bad {
      background: #ef4444;
    }
    @keyframes pulse {
      50% {
        box-shadow: 0 0 0 5px rgba(99, 102, 241, 0.22);
      }
    }
  `,
})
export class ScanBadge {
  readonly scan = input.required<TaskRecord>();
  private readonly t = inject(LanguageService).t;
  protected readonly label = computed(() => statusLabel(this.t(), this.scan()));
  protected readonly tone = computed(() => {
    if (isActive(this.scan())) return 'active';
    const tones: Record<string, string> = { achieved: 'ok', paused: 'warn', failed: 'bad' };
    return tones[this.scan().status] ?? '';
  });
}
