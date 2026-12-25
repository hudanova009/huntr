import { ChangeDetectionStrategy, Component, inject, signal } from '@angular/core';
import { HavenApi } from '../../api/haven-api';
import { LanguageService } from '../../core/language.service';
import { fieldText } from '../../ui/code-source-form';
import { Icon } from '../../ui/icon';

type SpeedName = 'quiet' | 'balanced' | 'aggressive' | 'off';

/** How many requests HAVEN may send to one host. */
@Component({
  selector: 'app-speed',
  imports: [Icon],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <div class="choices">
      @for (name of names; track name) {
        <button type="button" class="select-card" [class.selected]="current() === name" [attr.aria-pressed]="current() === name" [disabled]="saving()" (click)="save(name)">
          <b>{{ t().config.speed[name].title }}</b>
          <span class="pill">{{ t().config.speed[name].rate }}</span>
          <small>{{ t().config.speed[name].hint }}</small>
        </button>
      }
    </div>

    <form class="card" novalidate (submit)="$event.preventDefault(); save(current())">
      <label>
        {{ t().config.speed.userAgent }}
        <input name="user-agent" [value]="userAgent()" placeholder="HAVEN-AuthorizedAudit/1.0" spellcheck="false" (input)="userAgent.set(text($event))" />
      </label>
      <p class="hint-text">{{ t().config.speed.userAgentHint }}</p>
      <div class="row">
        <button type="submit" class="secondary" [disabled]="saving()">{{ t().common.save }}</button>
        @if (saved()) {
          <span class="done" role="status"><app-icon name="check" [size]="15" /> {{ t().settings.saved }}</span>
        }
      </div>
    </form>
    <p class="muted">{{ t().config.speed.untilRestart }}</p>

    @if (stats().length) {
      <section class="card">
        <h2>{{ t().config.speed.sent }}</h2>
        <table>
          <tbody>
            @for (s of stats(); track s.host) {
              <tr>
                <td>{{ s.host }}</td>
                <td>{{ s.sent }}</td>
              </tr>
            }
          </tbody>
        </table>
      </section>
    }
  `,
  styles: `
    .choices {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(165px, 1fr));
      gap: 0.8rem;
      margin-bottom: 1.1rem;
    }
    .select-card {
      align-items: flex-start;
      justify-content: flex-start;
      gap: 0.5rem;
    }
    small {
      color: var(--muted);
      font-weight: 400;
      line-height: 1.45;
    }
    td:last-child {
      text-align: right;
      font-variant-numeric: tabular-nums;
    }
    .muted {
      font-size: 0.84rem;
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
export class Speed {
  private readonly api = inject(HavenApi);
  protected readonly t = inject(LanguageService).t;
  protected readonly text = fieldText;
  protected readonly names: SpeedName[] = ['quiet', 'balanced', 'aggressive', 'off'];
  protected readonly current = signal<SpeedName | null>(null);
  protected readonly userAgent = signal('');
  protected readonly stats = signal<{ host: string; sent: number }[]>([]);
  protected readonly saving = signal(false);
  protected readonly saved = signal(false);

  constructor() {
    this.api.getEgressProfile().subscribe({
      next: ({ profile, stats }) => {
        this.current.set(profile.name as SpeedName);
        this.userAgent.set(profile.user_agent ?? '');
        this.stats.set(stats);
      },
      error: () => undefined, // shown as a notification
    });
  }

  protected save(name: SpeedName | null): void {
    if (!name || this.saving()) return; // not loaded yet
    this.saving.set(true);
    this.saved.set(false);
    this.api.setEgressProfile(name, this.userAgent().trim() || undefined).subscribe({
      next: () => {
        this.saving.set(false);
        this.saved.set(true);
        this.current.set(name);
      },
      error: () => this.saving.set(false),
    });
  }
}
