import { ChangeDetectionStrategy, Component, computed, effect, inject, signal, untracked } from '@angular/core';
import { HavenApi, TrafficExchange } from '../../api/haven-api';
import { errorText } from '../../core/http-error.interceptor';
import { relativeTime } from '../../core/labels';
import { LanguageService } from '../../core/language.service';
import { perScan } from '../../core/per-scan';
import { WebsiteStore } from '../../core/website-store';
import { fieldText } from '../../ui/code-source-form';
import { Icon } from '../../ui/icon';

interface Detail {
  exchange: TrafficExchange;
  request_body: string;
  response_body: string;
}

@Component({
  selector: 'app-traffic',
  imports: [Icon],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <header class="head">
      <h1>{{ t().pages['lalu-lintas'] }}</h1>
      <p class="muted">{{ t().traffic.hint }}</p>
    </header>
    <form class="row search" novalidate (submit)="$event.preventDefault(); search()">
      <input name="host" [attr.aria-label]="t().traffic.host" [placeholder]="t().traffic.host" [value]="host()" (input)="host.set(text($event))" />
      <input name="q" class="wide" [attr.aria-label]="t().traffic.query" [placeholder]="t().traffic.query" [value]="q()" (input)="q.set(text($event))" />
      <button type="submit" class="secondary"><app-icon name="search" [size]="16" /> {{ t().traffic.search }}</button>
    </form>

    <div class="columns">
      <section class="card list">
        @if (records.failed()) {
          <p class="muted">{{ t().common.notLoaded }}</p>
        } @else if (!records.data()) {
          <div class="skeleton"></div>
        } @else {
          @for (x of records.data()!.exchanges; track x.id) {
            <button type="button" class="record" [class.selected]="detail()?.exchange?.id === x.id" [attr.aria-pressed]="detail()?.exchange?.id === x.id" (click)="show(x)">
              <span class="between">
                <b>{{ x.method }}</b> <span class="pill {{ tone(x.status_code) }}">{{ x.status_code }}</span>
              </span>
              <span class="url">{{ x.url }}</span>
              <small>{{ ago(x.captured_at) }} · {{ x.duration_ms }} ms</small>
            </button>
          } @empty {
            <p class="muted">{{ t().traffic.none }}</p>
          }
        }
      </section>

      <section class="card">
        @if (error()) {
          <p class="notice bad" role="alert"><app-icon name="alert" /> {{ error() }}</p>
        }
        @if (detail(); as d) {
          <div class="between">
            <h2>{{ d.exchange.method }} {{ d.exchange.host }}</h2>
            <button type="button" class="secondary sm" [disabled]="sending()" (click)="replay(d.exchange)"><app-icon name="refresh" [size]="15" /> {{ t().traffic.replay }}</button>
          </div>
          @if (replayed(); as r) {
            <p class="notice ok" role="status"><app-icon name="check" /> {{ t().traffic.answered(r.status_code, r.duration_ms) }}</p>
          }
          <h3>{{ t().traffic.request }}</h3>
          <pre>{{ d.exchange.req_head }}</pre>
          @if (d.request_body) {
            <pre>{{ d.request_body }}</pre>
          }
          <h3>{{ t().traffic.response }}</h3>
          <pre>{{ d.exchange.resp_head }}</pre>
          @if (d.response_body) {
            <pre>{{ d.response_body }}</pre>
          }
        } @else {
          <p class="muted">{{ t().traffic.choose }}</p>
        }
      </section>
    </div>
  `,
  styles: `
    .head p {
      margin: 0 0 1.3rem;
    }
    .search {
      margin-bottom: 1.1rem;
    }
    .search input {
      flex: 1;
      min-width: 150px;
      margin: 0;
    }
    .search .wide {
      flex: 2;
    }
    .columns {
      display: grid;
      grid-template-columns: minmax(0, 2fr) minmax(0, 3fr);
      gap: 1.1rem;
      align-items: start;
    }
    .list {
      max-height: 72vh;
      overflow-y: auto;
      padding: 0.6rem;
    }
    .list p {
      margin: 0.6rem;
    }
    .record {
      display: block;
      width: 100%;
      padding: 0.6rem 0.7rem;
      border: 0;
      border-radius: 9px;
      background: transparent;
      color: var(--text);
      font-weight: 400;
      text-align: left;
    }
    .record:hover {
      background: rgba(99, 102, 241, 0.07);
      box-shadow: none;
      transform: none;
    }
    .record.selected {
      background: rgba(99, 102, 241, 0.15);
    }
    .url {
      display: block;
      margin: 0.25rem 0;
      font-size: 0.82rem;
      overflow-wrap: anywhere;
    }
    .record small {
      color: var(--muted);
    }
    h2 {
      margin: 0;
      overflow-wrap: anywhere;
    }
    h3 {
      margin: 1.1rem 0 0.4rem;
    }
    .notice {
      margin: 0.8rem 0 0;
    }
    pre {
      max-height: 320px;
      margin: 0 0 0.6rem;
      overflow: auto;
      white-space: pre-wrap;
      overflow-wrap: anywhere;
    }
    .skeleton {
      height: 260px;
      border-radius: 10px;
    }
    @media (max-width: 1000px) {
      .columns {
        grid-template-columns: minmax(0, 1fr);
      }
      .list {
        max-height: 44vh;
      }
    }
  `,
})
export class Traffic {
  private readonly store = inject(WebsiteStore);
  private readonly api = inject(HavenApi);
  private readonly language = inject(LanguageService);
  protected readonly t = this.language.t;
  protected readonly text = fieldText;

  protected readonly host = signal('');
  protected readonly q = signal('');
  /** What was typed when "search" was last pressed. */
  private filter = { host: '', q: '' };
  protected readonly records = perScan((task_id) => this.api.searchTraffic({ task_id, ...this.filter }));

  private readonly opened = signal<{ scan: number; detail: Detail } | null>(null);
  protected readonly detail = computed(() => {
    const o = this.opened();
    return o && o.scan === this.store.scan()?.id ? o.detail : null;
  });
  protected readonly sending = signal(false);
  protected readonly replayed = signal<TrafficExchange | null>(null);
  protected readonly error = signal('');

  /** Goes up with every press, so a late answer never shows under another record. */
  private turn = 0;

  constructor() {
    effect(() => {
      this.store.scanId();
      untracked(() => this.begin());
    });
  }

  private begin(): number {
    this.sending.set(false);
    this.replayed.set(null);
    this.error.set('');
    return ++this.turn;
  }

  protected search(): void {
    this.filter = { host: this.host().trim(), q: this.q().trim() };
    this.records.refresh();
  }

  protected show(record: TrafficExchange): void {
    const scan = this.store.scan()!.id;
    const turn = this.begin();
    this.api.getTrafficDetail(record.id).subscribe({
      next: (detail) => turn === this.turn && this.opened.set({ scan, detail }),
      error: (e) => turn === this.turn && this.error.set(errorText(this.t(), e)),
    });
  }

  protected replay(record: TrafficExchange): void {
    const turn = this.begin();
    this.sending.set(true);
    this.api.replayTraffic(record.id).subscribe({
      next: ({ replayed }) => {
        this.records.refresh();
        if (turn !== this.turn) return;
        this.sending.set(false);
        this.replayed.set(replayed);
      },
      error: (e) => {
        if (turn !== this.turn) return;
        this.sending.set(false);
        this.error.set(errorText(this.t(), e));
      },
    });
  }

  protected tone(status: number): string {
    if (status >= 500) return 'critical';
    if (status >= 400) return 'medium';
    return status >= 200 && status < 300 ? 'ok' : '';
  }

  protected ago(iso: string): string {
    return relativeTime(this.language.lang(), iso);
  }
}
