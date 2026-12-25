import { ChangeDetectionStrategy, Component, inject } from '@angular/core';
import { Router } from '@angular/router';
import { ActiveScan } from '../api/huntr-api';
import { ActiveScans } from '../core/active-scans';
import { LanguageService } from '../core/language.service';
import { scanLink } from '../core/scan-status';
import { Menu } from './menu';

/** What HUNTR works on now; choosing a row shows that scan. */
@Component({
  selector: 'app-active-scans-menu',
  imports: [Menu],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <app-menu class="across" icon="activity" [label]="t().activeScans.title" [count]="now.known() ? '' + now.active().length : '–'">
      @for (scan of now.scans(); track scan.id) {
        <button type="button" (click)="open(scan)">
          <span class="row">
            <span class="between"><b>{{ scan.website_name }}</b>&ngsp;<span class="percent">{{ percent(scan) }}%</span></span>&ngsp;
            <small>{{ t().scan.number(scan.id) }} · {{ doing(scan) }}</small>&ngsp;
            <span class="progress-track"><span class="progress-fill" [style.width.%]="percent(scan)"></span></span>
            @if (scan.pending_approvals) {
              <span class="pill warn">{{ t().home.waiting }}</span>
            }
          </span>
        </button>
      } @empty {
        <p>{{ now.known() ? t().activeScans.none : t().activeScans.unknown }}</p>
      }
    </app-menu>
  `,
  styles: `
    .row {
      flex: 1;
      min-width: 0;
      display: grid;
      gap: 0.3rem;
    }
    .between {
      gap: 0.8rem;
    }
    b,
    small {
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
    small,
    p {
      color: var(--muted);
    }
    .percent {
      font-variant-numeric: tabular-nums;
    }
    .progress-track {
      height: 5px;
    }
    .progress-track,
    .progress-fill {
      display: block;
    }
    .pill {
      justify-self: start;
    }
    p {
      margin: 0;
      padding: 0.6rem 0.65rem;
      font-size: 0.85rem;
    }
  `,
})
export class ActiveScansMenu {
  protected readonly now = inject(ActiveScans);
  protected readonly t = inject(LanguageService).t;
  private readonly router = inject(Router);

  protected open(scan: ActiveScan): void {
    this.router.navigate(scanLink(this.router.url, scan));
  }

  protected doing(scan: ActiveScan): string {
    const { fixes, progress } = scan;
    return scan.active || !fixes ? (progress?.phase ?? '') : this.t().activeScans.preparing(fixes.ready, fixes.total);
  }

  protected percent(scan: ActiveScan): number {
    const { fixes, progress } = scan;
    return scan.active || !fixes?.total ? (progress?.percent ?? 0) : Math.round((100 * fixes.ready) / fixes.total);
  }
}
