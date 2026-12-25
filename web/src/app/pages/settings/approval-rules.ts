import { ChangeDetectionStrategy, Component, inject, signal } from '@angular/core';
import { HuntrApi, InterceptRule } from '../../api/huntr-api';
import { errorText } from '../../core/http-error.interceptor';
import { LanguageService } from '../../core/language.service';
import { fieldText } from '../../ui/code-source-form';
import { Icon } from '../../ui/icon';

type Match = 'argv' | 'string' | 'regex';

/** Options and shell signs are never part of a command rule; the server would then block every command. */
const NOT_A_PROGRAM = /^-|[;&|<>`$()]/;

/** Which actions of the AI are always allowed, always refused, or need a yes. */
@Component({
  selector: 'app-approval-rules',
  imports: [Icon],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <form class="card" novalidate (submit)="$event.preventDefault(); save()">
      <h2>{{ t().config.rules.add }}</h2>
      <div class="pair">
        <label>
          {{ t().config.rules.name }}
          <input name="rule-name" [value]="name()" (input)="name.set(text($event))" />
        </label>
        <label>
          {{ t().config.rules.action }}
          <select name="action" (change)="action.set(text($event))">
            @for (a of actions; track a) {
              <option [value]="a" [selected]="a === action()">{{ t().config.rules.actions[a] }}</option>
            }
          </select>
        </label>
        <label>
          {{ t().config.rules.match }}
          <select name="match" (change)="setMatch(text($event))">
            @for (m of matches; track m) {
              <option [value]="m" [selected]="m === match()">{{ t().config.rules.matches[m] }}</option>
            }
          </select>
        </label>
        <label>
          {{ t().config.rules.pattern[match()] }}
          <input name="pattern" [value]="pattern()" [placeholder]="match() === 'argv' ? 'git push' : ''" spellcheck="false" (input)="pattern.set(text($event))" />
        </label>
      </div>
      @if (match() === 'argv') {
        <p class="hint-text">{{ t().config.rules.commandHint }}</p>
      }
      <details>
        <summary>{{ t().common.advanced }}</summary>
        <div class="pair">
          @if (match() !== 'argv') {
            <label>
              {{ t().config.rules.tool }}
              <select name="tool" (change)="tool.set(text($event))">
                @for (name of tools; track name) {
                  <option [value]="name" [selected]="name === tool()">{{ name === '*' ? t().config.rules.anyTool : name }}</option>
                }
              </select>
            </label>
          }
          <label>
            {{ t().config.rules.priority }}
            <input name="rule-priority" type="number" [value]="priority()" (input)="priority.set(+text($event))" />
          </label>
        </div>
      </details>
      @if (error()) {
        <p class="notice bad" role="alert"><app-icon name="alert" /> {{ error() }}</p>
      }
      <button type="submit" [disabled]="saving()">{{ t().config.rules.save }}</button>
    </form>

    @if (rules(); as list) {
      <section class="card">
        <h2>{{ t().config.rules.active }}</h2>
        <div class="scroll">
          <table>
            <thead>
              <tr>
                <th>{{ t().config.rules.name }}</th>
                <th>{{ t().config.rules.pattern.string }}</th>
                <th>{{ t().config.rules.action }}</th>
                <th>{{ t().config.rules.order }}</th>
              </tr>
            </thead>
            <tbody>
              @for (r of list; track r.id) {
                <tr>
                  <td>
                    <b>{{ r.name }}</b>
                    <small>{{ r.tool_name === '*' ? t().config.rules.anyTool : r.tool_name }}</small>
                  </td>
                  <td>
                    <code>{{ shown(r) }}</code>
                    <small>{{ matchName(r) }}</small>
                  </td>
                  <td>
                    <span class="pill" [class.critical]="r.action === 'deny'" [class.warn]="r.action === 'ask'" [class.ok]="r.action === 'allow'">{{ actionName(r) }}</span>
                  </td>
                  <td>{{ r.priority }}</td>
                </tr>
              } @empty {
                <tr>
                  <td colspan="4" class="muted">{{ t().config.rules.none }}</td>
                </tr>
              }
            </tbody>
          </table>
        </div>
      </section>
    }
  `,
  styles: `
    .pair {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(250px, 1fr));
      gap: 0 0.9rem;
    }
    .scroll {
      overflow-x: auto;
    }
    small {
      display: block;
      color: var(--muted);
    }
    code {
      overflow-wrap: anywhere;
    }
  `,
})
export class ApprovalRules {
  private readonly api = inject(HuntrApi);
  protected readonly t = inject(LanguageService).t;
  protected readonly text = fieldText;

  protected readonly matches: Match[] = ['argv', 'string', 'regex'];
  protected readonly actions = ['ask', 'deny', 'allow'] as const;
  protected readonly tools = ['*', 'bash_exec', 'web_fetch', 'raw_http', 'race_http', 'browser_navigate', 'browser_click', 'browser_fill', 'auth_login', 'identity_diff'];

  protected readonly name = signal('');
  protected readonly match = signal<Match>('argv');
  protected readonly pattern = signal('');
  protected readonly action = signal<string>('ask');
  protected readonly tool = signal('*');
  protected readonly priority = signal(150);
  protected readonly rules = signal<InterceptRule[] | null>(null);
  protected readonly saving = signal(false);
  protected readonly error = signal('');

  constructor() {
    this.load();
  }

  private load(): void {
    this.api.listInterceptRules().subscribe({
      next: ({ rules }) => this.rules.set(rules),
      error: () => undefined, // shown as a notification
    });
  }

  protected setMatch(match: string): void {
    this.match.set(match as Match);
    this.error.set('');
  }

  protected save(): void {
    if (this.saving()) return;
    const t = this.t().config.rules;
    const command = this.match() === 'argv';
    const words = this.pattern().trim().split(/\s+/).filter(Boolean);
    if (!this.name().trim() || !words.length) return this.error.set(t.incomplete);
    if (command && words.some((w) => NOT_A_PROGRAM.test(w))) return this.error.set(t.noOptions);
    this.error.set('');
    this.saving.set(true);
    this.api
      .createInterceptRule({
        name: this.name().trim(),
        tool_name: command ? 'bash_exec' : this.tool(),
        match_type: this.match(),
        pattern: command ? JSON.stringify(words) : this.pattern().trim(),
        action: this.action(),
        priority: this.priority(),
      })
      .subscribe({
        next: () => {
          this.saving.set(false);
          this.name.set('');
          this.pattern.set('');
          this.load();
        },
        error: (e) => {
          this.saving.set(false);
          this.error.set(errorText(this.t(), e));
        },
      });
  }

  protected shown(r: InterceptRule): string {
    if (r.match_type !== 'argv') return r.pattern;
    try {
      return (JSON.parse(r.pattern) as string[]).join(' ');
    } catch {
      return r.pattern;
    }
  }

  protected matchName(r: InterceptRule): string {
    return this.t().config.rules.matches[r.match_type as Match] ?? r.match_type;
  }

  protected actionName(r: InterceptRule): string {
    return this.t().config.rules.actions[r.action as 'ask'] ?? r.action;
  }
}
