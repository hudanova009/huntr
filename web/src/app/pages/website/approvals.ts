import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';
import { HuntrApi, PendingApproval } from '../../api/huntr-api';
import { relativeTime } from '../../core/labels';
import { LanguageService } from '../../core/language.service';
import { perScan } from '../../core/per-scan';
import { WebsiteStore } from '../../core/website-store';
import { Empty } from '../../ui/empty';
import { Icon } from '../../ui/icon';

/** Commands the AI may only run after a person said yes. */
@Component({
  selector: 'app-approvals',
  imports: [Icon, Empty],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <header class="head">
      <h1>{{ t().pages.persetujuan }}</h1>
      <p class="muted">{{ t().approvals.hint }}</p>
    </header>

    @if (items.failed()) {
      <p class="muted">{{ t().common.notLoaded }}</p>
    } @else if (!items.data()) {
      <div class="skeleton"></div>
    } @else {
      @for (p of waiting(); track p.id) {
        <article class="card waiting">
          <div class="between">
            <h2>{{ tool(p) }}</h2>
            <small>{{ p.agent_name }} · {{ ago(p.created_at) }}</small>
          </div>
          <p>{{ p.reason }}</p>
          <pre>{{ content(p) }}</pre>
          <div class="row">
            <button type="button" [disabled]="sent().has(p.id)" (click)="decide(p, true)"><app-icon name="check" [size]="16" /> {{ t().approvals.allow }}</button>
            <button type="button" class="secondary" [disabled]="sent().has(p.id)" (click)="decide(p, false)">{{ t().approvals.refuse }}</button>
          </div>
        </article>
      } @empty {
        <app-empty kind="clear" [title]="t().approvals.none" [text]="t().approvals.noneText" />
      }

      @if (past().length) {
        <section class="card past">
          <h2>{{ t().approvals.past }}</h2>
          @for (p of past(); track p.id) {
            <details>
              <summary>
                <span class="pill" [class.ok]="p.status === 'approved'">{{ status(p) }}</span>
                <span class="what">{{ content(p) }}</span>
                <small>{{ ago(p.created_at) }}</small>
              </summary>
              <p>{{ p.reason }}</p>
              <pre>{{ content(p) }}</pre>
            </details>
          }
        </section>
      }
    }
  `,
  styles: `
    .head p {
      margin: 0 0 1.3rem;
    }
    .card {
      margin-bottom: 1.1rem;
    }
    .waiting {
      border-left: 4px solid #f59e0b;
    }
    h2 {
      margin-top: 0;
    }
    small {
      color: var(--muted);
    }
    p {
      font-size: 0.89rem;
      line-height: 1.55;
    }
    pre {
      max-height: 260px;
      overflow: auto;
      white-space: pre-wrap;
      overflow-wrap: anywhere;
    }
    .past details {
      padding: 0.6rem 0;
      border-top: 1px solid var(--border);
    }
    .past summary {
      width: auto;
      display: flex;
      gap: 0.7rem;
      align-items: center;
      color: var(--text);
      font-weight: 400;
    }
    .what {
      flex: 1;
      min-width: 0;
      overflow: hidden;
      font-size: 0.85rem;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
    .skeleton {
      height: 180px;
      border-radius: 14px;
    }
  `,
})
export class Approvals {
  private readonly store = inject(WebsiteStore);
  private readonly api = inject(HuntrApi);
  private readonly language = inject(LanguageService);
  protected readonly t = this.language.t;

  protected readonly items = perScan((task_id) => this.api.listPendingApprovals({ task_id, all: true }));
  private readonly all = computed(() => this.items.data()?.pending ?? []);
  protected readonly waiting = computed(() => this.all().filter((p) => p.status === 'pending'));
  protected readonly past = computed(() => this.all().filter((p) => p.status !== 'pending'));
  /** Answered here; their buttons stay off until the list is loaded again. */
  protected readonly sent = signal<ReadonlySet<number>>(new Set());

  protected decide(p: PendingApproval, yes: boolean): void {
    if (this.sent().has(p.id)) return;
    this.sent.update((s) => new Set(s).add(p.id));
    this.api.decideApproval(p.id, yes).subscribe({
      next: () => {
        this.items.refresh();
        this.store.refresh();
      },
      error: () => this.sent.update((s) => new Set([...s].filter((id) => id !== p.id))),
    });
  }

  protected tool(p: PendingApproval): string {
    return p.tool_name === 'bash_exec' ? this.t().approvals.command : p.tool_name;
  }

  protected content(p: PendingApproval): string {
    try {
      const input = JSON.parse(p.input_json);
      return typeof input.command === 'string' ? input.command : JSON.stringify(input, null, 2);
    } catch {
      return p.input_json;
    }
  }

  protected status(p: PendingApproval): string {
    return (this.t().approvals.status as Record<string, string>)[p.status] ?? p.status;
  }

  protected ago(iso: string): string {
    return relativeTime(this.language.lang(), iso);
  }
}
