import { ChangeDetectionStrategy, Component, inject, signal } from '@angular/core';
import { Router, RouterLink } from '@angular/router';
import { HavenApi, TaskRecord } from '../../api/haven-api';
import { scanTypeName } from '../../core/goal-templates';
import { relativeTime } from '../../core/labels';
import { LanguageService } from '../../core/language.service';
import { canResume, landingPage } from '../../core/scan-status';
import { WebsiteStore } from '../../core/website-store';
import { ConfirmService } from '../../ui/confirm';
import { Empty } from '../../ui/empty';
import { Icon } from '../../ui/icon';
import { Menu } from '../../ui/menu';
import { ScanBadge } from '../../ui/scan-badge';

@Component({
  selector: 'app-history',
  imports: [RouterLink, Icon, Menu, ScanBadge, Empty],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <header class="between head">
      <div>
        <h1>{{ t().pages.riwayat }}</h1>
        <p class="muted">{{ t().history.hint }}</p>
      </div>
      @if (store.scans().length) {
        <button type="button" class="secondary" [disabled]="store.busy() || !store.website()?.url" [title]="store.busy() ? t().scan.waitForOther : ''" (click)="store.starting.set(true)">
          <app-icon name="refresh" [size]="16" /> {{ t().scan.again }}
        </button>
      }
    </header>

    @for (s of store.scans(); track s.id) {
      <article class="card scan">
        <a class="main" [routerLink]="link(s)">
          <b>{{ t().scan.number(s.id) }}</b>
          <span class="what">
            {{ s.title }}
            <small>{{ typeName(s) }} · {{ ago(s.created_at) }}</small>
          </span>
          <app-scan-badge [scan]="s" />
          <span class="count">{{ t().progress.findings(s.progress?.findings_count ?? 0) }}</span>
        </a>
        <div class="row">
          @if (s.status === 'running') {
            <button type="button" class="secondary sm" [disabled]="sending().has(s.id)" (click)="toggle(s)"><app-icon name="pause" [size]="14" /> {{ t().progress.pause }}</button>
          } @else if (canResume(s)) {
            <button type="button" class="secondary sm" [disabled]="sending().has(s.id) || store.busy()" [title]="store.busy() ? t().scan.waitForOther : ''" (click)="toggle(s)"><app-icon name="play" [size]="14" /> {{ t().progress.resume }}</button>
          }
          <app-menu [label]="t().findings.more" icon="more" [iconOnly]="true" look="ghost icon">
            <button type="button" class="danger" (click)="remove(s)"><app-icon name="trash" [size]="15" /> {{ t().common.delete }}</button>
          </app-menu>
        </div>
      </article>
    } @empty {
      <app-empty kind="scan" [title]="t().site.noScanTitle" [text]="t().site.noScanText">
        @if (store.website()?.url) {
          <button type="button" (click)="store.starting.set(true)"><app-icon name="play" [size]="16" /> {{ t().scan.start }}</button>
        } @else {
          <a class="btn" [routerLink]="['/website', store.website()?.id, 'atur']">{{ t().site.enterAddress }}</a>
        }
      </app-empty>
    }
  `,
  styles: `
    .head {
      margin-bottom: 1.3rem;
    }
    .head p {
      margin: 0;
    }
    .scan {
      display: flex;
      flex-wrap: wrap;
      gap: 0.6rem 1rem;
      align-items: center;
      margin-bottom: 0.7rem;
      padding: 0.85rem 1.1rem;
    }
    .main {
      flex: 1 1 420px;
      display: flex;
      flex-wrap: wrap;
      gap: 0.4rem 1.2rem;
      align-items: center;
      min-width: 0;
      color: var(--text);
      font-size: 0.89rem;
      text-decoration: none;
    }
    .main b {
      color: var(--text-strong);
      white-space: nowrap;
    }
    .main:hover b {
      color: var(--link);
    }
    .what {
      flex: 1 1 200px;
      min-width: 0;
      overflow-wrap: anywhere;
    }
    small {
      display: block;
      color: var(--muted);
    }
    .count {
      min-width: 74px;
      text-align: right;
    }
  `,
})
export class History {
  protected readonly store = inject(WebsiteStore);
  private readonly api = inject(HavenApi);
  private readonly confirm = inject(ConfirmService);
  private readonly router = inject(Router);
  private readonly language = inject(LanguageService);
  protected readonly t = this.language.t;
  protected readonly canResume = canResume;
  protected readonly sending = signal<ReadonlySet<number>>(new Set());

  protected link(s: TaskRecord): unknown[] {
    return ['/website', s.website_id, 'scan', s.id, landingPage(s)];
  }

  protected toggle(s: TaskRecord): void {
    if (this.sending().has(s.id)) return;
    this.sending.update((all) => new Set(all).add(s.id));
    const done = () => {
      this.sending.update((all) => new Set([...all].filter((id) => id !== s.id)));
      this.store.refresh();
    };
    (s.status === 'running' ? this.api.pauseTask(s.id) : this.api.startTask(s.id)).subscribe({ next: done, error: done });
  }

  protected async remove(s: TaskRecord): Promise<void> {
    const t = this.t();
    const yes = await this.confirm.ask({
      title: t.history.removeTitle(s.id),
      message: [t.history.removeText, s.applied_patches ? t.history.removeFixes(s.applied_patches) : ''].filter(Boolean).join('\n\n'),
      confirmLabel: t.common.delete,
      danger: true,
    });
    if (!yes) return;
    this.api.deleteTask(s.id).subscribe(() => {
      const last = this.store.scans().every((other) => other.id === s.id);
      this.store.removed(s.id);
      if (last) this.router.navigate(['/website', s.website_id]);
    });
  }

  protected typeName(s: TaskRecord): string {
    return scanTypeName(this.t(), s.scan_type);
  }

  protected ago(iso: string): string {
    return relativeTime(this.language.lang(), iso);
  }
}
