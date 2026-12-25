import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';
import { Observable } from 'rxjs';
import { HavenApi, RaceResult, RawHttpResult } from '../../api/haven-api';
import { errorText } from '../../core/http-error.interceptor';
import { LanguageService } from '../../core/language.service';
import { fieldText } from '../../ui/code-source-form';
import { Icon } from '../../ui/icon';

/** Sends requests exactly as written, alone or many at the same moment. */
@Component({
  selector: 'app-http-lab',
  imports: [Icon],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <div class="columns">
      <form class="card" novalidate (submit)="$event.preventDefault(); send()">
        <div class="fields">
          <label class="method">
            {{ t().access.method }}
            <input name="lab-method" [value]="method()" spellcheck="false" (input)="method.set(text($event))" />
          </label>
          <label class="grow">
            {{ t().config.lab.url }}
            <input name="lab-url" type="url" [value]="url()" placeholder="http://127.0.0.1:3000/" spellcheck="false" (input)="url.set(text($event))" />
          </label>
        </div>
        <label>
          {{ t().config.lab.headers }}
          <textarea name="lab-headers" rows="4" [value]="headers()" spellcheck="false" (input)="headers.set(text($event))"></textarea>
        </label>
        <label>
          {{ t().config.lab.body }}
          <textarea name="lab-body" rows="4" [value]="body()" spellcheck="false" (input)="body.set(text($event))"></textarea>
        </label>
        <details>
          <summary>{{ t().common.advanced }}</summary>
          <label>
            {{ t().config.lab.raw }}
            <textarea name="lab-raw" rows="4" [value]="raw()" spellcheck="false" (input)="raw.set(text($event))"></textarea>
          </label>
          <p class="hint-text">{{ t().config.lab.rawHint }}</p>
        </details>
        <div class="row">
          <button type="submit" [disabled]="sending() || !url().trim()">{{ t().config.lab.send }}</button>
          <button type="button" class="secondary" [disabled]="sending() || !url().trim()" (click)="race()">{{ t().config.lab.sendTogether }}</button>
          <input class="times" name="lab-count" type="number" min="2" max="32" [attr.aria-label]="t().config.lab.count" [value]="count()" (input)="count.set(+text($event))" />
          <span class="muted">{{ t().config.lab.times }}</span>
        </div>
        <p class="hint-text after">{{ t().config.lab.togetherHint }}</p>
      </form>

      <section class="card" aria-live="polite">
        <h2>{{ t().config.lab.answer }}</h2>
        @if (sending()) {
          <p class="muted"><span class="spinner"></span> {{ t().common.loading }}</p>
        } @else if (error()) {
          <p class="notice bad"><app-icon name="alert" /> {{ error() }}</p>
        } @else if (single(); as r) {
          <p class="muted">{{ r.duration_ms }} ms</p>
          @if (r.error) {
            <p class="notice warn"><app-icon name="alert" /> {{ r.error }}</p>
          }
          <pre>{{ r.raw_response_head }}</pre>
          <pre>{{ r.body }}</pre>
        } @else if (together(); as r) {
          <p class="muted">{{ t().config.lab.within(r.count, r.time_window_ms) }}</p>
          <div class="row">
            @for (s of spread(); track s.status) {
              <span class="pill">{{ s.times }} × {{ s.status === '0' ? t().access.failed : s.status }}</span>
            }
          </div>
          @for (a of r.attempts; track $index) {
            <details>
              <summary>#{{ $index + 1 }} · {{ a.status_line || a.error }}</summary>
              <pre>{{ a.raw_response_head }}{{ a.body }}</pre>
            </details>
          }
        } @else {
          <p class="muted">{{ t().config.lab.nothing }}</p>
        }
      </section>
    </div>
  `,
  styles: `
    .columns {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(min(380px, 100%), 1fr));
      gap: 1.1rem;
      align-items: start;
    }
    .card {
      min-width: 0;
    }
    .fields {
      display: flex;
      flex-wrap: wrap;
      gap: 0 0.7rem;
    }
    .method {
      flex: 0 0 110px;
    }
    .grow {
      flex: 1 1 220px;
    }
    .times {
      width: 72px;
      margin: 0;
    }
    .hint-text.after {
      margin: 0.8rem 0 0;
    }
    pre {
      max-height: 420px;
      overflow: auto;
      white-space: pre-wrap;
      overflow-wrap: anywhere;
    }
    details {
      margin-top: 0.7rem;
    }
  `,
})
export class HttpLab {
  private readonly api = inject(HavenApi);
  protected readonly t = inject(LanguageService).t;
  protected readonly text = fieldText;

  protected readonly method = signal('GET');
  protected readonly url = signal('');
  protected readonly headers = signal('User-Agent: HAVEN-WireLab/0.2');
  protected readonly body = signal('');
  protected readonly raw = signal('');
  protected readonly count = signal(5);
  protected readonly sending = signal(false);
  protected readonly error = signal('');
  protected readonly single = signal<RawHttpResult | null>(null);
  protected readonly together = signal<RaceResult | null>(null);
  protected readonly spread = computed(() => Object.entries(this.together()?.status_distribution ?? {}).map(([status, times]) => ({ status, times })));

  protected send(): void {
    this.run(this.api.sendRawHttp({ ...this.request(), raw_wire: this.raw().trim() ? this.raw() : undefined }), this.single);
  }

  protected race(): void {
    this.run(this.api.runRaceHttp({ single: this.request(), count: this.count() }), this.together);
  }

  private run<T>(sent: Observable<{ result: T }>, into: { set(value: T): void }): void {
    if (this.sending()) return;
    this.sending.set(true);
    this.error.set('');
    this.single.set(null);
    this.together.set(null);
    sent.subscribe({
      next: ({ result }) => {
        this.sending.set(false);
        into.set(result);
      },
      error: (e) => {
        this.sending.set(false);
        this.error.set(errorText(this.t(), e));
      },
    });
  }

  private request() {
    const headers = this.headers()
      .split('\n')
      .filter((line) => line.includes(':'))
      .map((line) => {
        const at = line.indexOf(':');
        return { name: line.slice(0, at).trim(), value: line.slice(at + 1).trim() };
      });
    return { method: this.method().trim() || 'GET', url: this.url().trim(), headers, body: this.body() };
  }
}
