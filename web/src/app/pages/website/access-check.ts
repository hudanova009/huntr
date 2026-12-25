import { ChangeDetectionStrategy, Component, inject, input, signal } from '@angular/core';
import { HuntrApi, IdentityDiffResult } from '../../api/huntr-api';
import { errorText } from '../../core/http-error.interceptor';
import { LanguageService } from '../../core/language.service';
import { fieldText } from '../../ui/code-source-form';
import { Icon } from '../../ui/icon';

const opened = (status: number) => status >= 200 && status < 300;

/** Sends one request as every test account and as a guest, and compares the answers. */
@Component({
  selector: 'app-access-check',
  imports: [Icon],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <form novalidate (submit)="$event.preventDefault(); run()">
      <div class="fields">
        <label class="method">
          {{ t().access.method }}
          <select name="check-method" [value]="method()" (change)="method.set(text($event))">
            @for (m of methods; track m) {
              <option [value]="m">{{ m }}</option>
            }
          </select>
        </label>
        <label class="grow">
          {{ t().access.url }}
          <input name="check-url" type="url" [value]="url()" placeholder="http://127.0.0.1:3000/api/admin/users" spellcheck="false" (input)="url.set(text($event))" />
        </label>
      </div>
      @if (method() !== 'GET') {
        <label>
          {{ t().access.body }}
          <textarea name="check-body" rows="3" [value]="body()" spellcheck="false" (input)="body.set(text($event))"></textarea>
        </label>
        <p class="notice warn"><app-icon name="alert" /> {{ t().access.changes }}</p>
      }
      <button type="submit" class="secondary sm" [disabled]="running() || !url().trim()">
        @if (running()) {
          <span class="spinner"></span>
        }
        {{ t().access.run }}
      </button>
    </form>

    @if (error()) {
      <p class="notice bad" role="alert"><app-icon name="alert" /> {{ error() }}</p>
    }
    @if (result(); as r) {
      @if (r.guest_accessible || r.identical_cross_role_200) {
        <p class="notice warn" role="status"><app-icon name="alert" /> {{ r.guest_accessible ? t().access.guestOpens : t().access.same }}</p>
      } @else {
        <p class="notice ok" role="status"><app-icon name="check" /> {{ t().access.differs }}</p>
      }
      <table>
        <thead>
          <tr>
            <th>{{ t().access.who }}</th>
            <th>{{ t().access.answer }}</th>
            <th>{{ t().access.size }}</th>
          </tr>
        </thead>
        <tbody>
          @for (row of r.matrix; track $index) {
            <tr>
              <td>{{ row.role }}</td>
              <td>
                <span class="pill" [class.critical]="row.guest && open(row.status)" [class.ok]="row.status === 401 || row.status === 403">{{ row.status || t().access.failed }}</span>
                @if (row.guest && open(row.status)) {
                  <b>{{ t().access.withoutLogin }}</b>
                }
                @if (row.error) {
                  <small>{{ row.error }}</small>
                }
              </td>
              <td>{{ row.body_len ?? 0 }} B</td>
            </tr>
          }
        </tbody>
      </table>
    }
  `,
  styles: `
    .fields {
      display: flex;
      flex-wrap: wrap;
      gap: 0 0.7rem;
    }
    .method {
      flex: 0 0 110px;
    }
    .grow {
      flex: 1 1 240px;
    }
    .notice {
      margin: 0.9rem 0;
    }
    td b {
      margin-left: 0.5rem;
      color: var(--bad);
      font-size: 0.82rem;
    }
    small {
      display: block;
      color: var(--muted);
    }
  `,
})
export class AccessCheck {
  readonly scanId = input.required<number>();
  private readonly api = inject(HuntrApi);
  protected readonly t = inject(LanguageService).t;
  protected readonly text = fieldText;
  protected readonly open = opened;
  protected readonly methods = ['GET', 'POST', 'PUT', 'PATCH', 'DELETE'];

  protected readonly url = signal('');
  protected readonly method = signal('GET');
  protected readonly body = signal('');
  protected readonly running = signal(false);
  protected readonly error = signal('');
  protected readonly result = signal<IdentityDiffResult | null>(null);

  protected run(): void {
    const url = this.url().trim();
    if (!url || this.running()) return;
    this.running.set(true);
    this.error.set('');
    this.result.set(null);
    const body = this.method() === 'GET' ? '' : this.body();
    this.api.runIdentityDiff(this.scanId(), { url, method: this.method(), body }).subscribe({
      next: (r) => {
        this.running.set(false);
        this.result.set(r);
      },
      error: (e) => {
        this.running.set(false);
        this.error.set(errorText(this.t(), e));
      },
    });
  }
}
