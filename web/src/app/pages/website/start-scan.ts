import { ChangeDetectionStrategy, Component, computed, inject, input, linkedSignal, output, signal } from '@angular/core';
import { Router, RouterLink } from '@angular/router';
import { HavenApi, WebsiteSummary } from '../../api/haven-api';
import { AppStatus } from '../../core/app-status.service';
import { GOAL_TEMPLATES, ScanTypeId } from '../../core/goal-templates';
import { errorText } from '../../core/http-error.interceptor';
import { LanguageService } from '../../core/language.service';
import { WebsiteStore } from '../../core/website-store';
import { fieldChecked, fieldText } from '../../ui/code-source-form';
import { Dialog } from '../../ui/dialog';
import { Icon } from '../../ui/icon';

@Component({
  selector: 'app-start-scan',
  imports: [RouterLink, Dialog, Icon],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <app-dialog [wide]="true" [title]="t().start.title(website().name)" (closed)="closed.emit()">
      <form novalidate (submit)="$event.preventDefault(); start()">
        <p class="muted">{{ t().start.hint }}</p>
        <div class="types">
          @for (kind of templates; track kind.id) {
            <button type="button" class="select-card" [class.selected]="type() === kind.id" [attr.aria-pressed]="type() === kind.id" (click)="type.set(kind.id)">
              <b><app-icon [name]="kind.icon" [size]="16" /> {{ t().scanTypes[kind.id].name }}</b>
              <small>{{ t().scanTypes[kind.id].summary }}</small>
            </button>
          }
        </div>
        <details>
          <summary>{{ t().common.advanced }}</summary>
          <label>
            {{ t().start.name }}
            <input name="title" [value]="title() ?? preset().title" (input)="title.set(text($event))" />
          </label>
          <label>
            {{ t().start.goal }}
            <textarea name="goal" rows="4" [value]="goal() ?? preset().goal" (input)="goal.set(text($event))"></textarea>
          </label>
          <label>
            {{ t().start.notes }}
            <textarea name="notes" rows="2" [value]="notes()" [placeholder]="t().start.notesExample" (input)="notes.set(text($event))"></textarea>
          </label>
          <label class="check"><input name="gate" type="checkbox" [checked]="gate()" (change)="gate.set(checked($event))" /> {{ t().start.gate }}</label>
          <label class="check"><input name="turbo" type="checkbox" [checked]="turbo()" (change)="turbo.set(checked($event))" /> {{ t().start.turbo }}</label>
          <label class="check"><input name="rotate" type="checkbox" [checked]="rotate()" (change)="rotate.set(checked($event))" /> {{ t().start.rotate }}</label>
        </details>
        @if (aiMissing()) {
          <div class="notice warn">
            <app-icon name="alert" />
            <span>{{ t().start.aiMissing }} <a routerLink="/pengaturan" [queryParams]="{ tab: 'ai' }">{{ t().config.ai.add }}</a></span>
          </div>
        }
        @if (store.blocked(); as why) {
          <div class="notice warn">
            <app-icon name="info" />
            <span>{{ why }} @if (!store.busy()) { <a routerLink="/pengaturan" [queryParams]="{ tab: 'kecepatan' }">{{ t().scan.changeLimit }}</a> }</span>
          </div>
        }
        @if (error()) {
          <div class="notice bad" role="alert"><app-icon name="alert" /> {{ error() }}</div>
        }
        <div class="row end">
          <button type="button" class="secondary" (click)="closed.emit()">{{ t().common.cancel }}</button>
          <button type="submit" [disabled]="sending() || aiMissing() || store.blocked()">
            @if (sending()) {
              <span class="spinner"></span>
            } @else {
              <app-icon name="play" [size]="15" />
            }
            {{ t().scan.start }}
          </button>
        </div>
      </form>
    </app-dialog>
  `,
  styles: `
    p {
      margin: 0 0 0.9rem;
      font-size: 0.87rem;
    }
    .types {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(210px, 1fr));
      gap: 0.6rem;
      margin-bottom: 1rem;
    }
    .select-card b {
      display: flex;
      align-items: center;
      gap: 0.45rem;
    }
    .select-card small {
      color: var(--muted);
      font-weight: 400;
      line-height: 1.45;
    }
    details {
      margin-bottom: 1rem;
    }
  `,
})
export class StartScan {
  private readonly api = inject(HavenApi);
  protected readonly store = inject(WebsiteStore);
  private readonly router = inject(Router);
  private readonly status = inject(AppStatus);
  protected readonly t = inject(LanguageService).t;

  readonly website = input.required<WebsiteSummary>();
  readonly closed = output<void>();

  protected readonly templates = GOAL_TEMPLATES;
  protected readonly text = fieldText;
  protected readonly checked = fieldChecked;

  protected readonly type = signal<ScanTypeId>('web-owasp');
  protected readonly preset = computed(() => this.t().scanTypes[this.type()]);
  /** Null while the text of the chosen kind is used. */
  protected readonly title = signal<string | null>(null);
  protected readonly goal = signal<string | null>(null);
  protected readonly notes = signal('');
  protected readonly gate = signal(true);
  protected readonly turbo = signal(false);
  protected readonly rotate = signal(false);
  /** Without an AI the scan would only wait. */
  protected readonly aiMissing = computed(() => this.status.health()?.llm_configured === false);
  protected readonly sending = signal(false);
  /** Outdated as soon as the scans that run are others. */
  protected readonly error = linkedSignal({ source: this.store.blocked, computation: () => '' });

  protected start(): void {
    if (this.sending() || this.aiMissing() || this.store.blocked()) return;
    const goal = this.goal()?.trim() || this.preset().goal;
    this.error.set('');
    this.sending.set(true);
    this.api
      .createWebsiteScan(this.website().id, {
        title: this.title()?.trim() || this.preset().title,
        goal,
        // Only scans with the same goal can be compared with each other later.
        scan_type: goal === this.preset().goal ? this.type() : 'custom',
        description: this.notes().trim(),
        target_gate: this.gate(),
        turbo_mode: this.turbo(),
        llm_rotate: this.rotate(),
        auto_start: true,
      })
      .subscribe({
        next: ({ task }) => {
          this.closed.emit();
          this.store.refresh();
          this.router.navigate(['/website', this.website().id, 'scan', task.id, 'progres']);
        },
        error: (e) => {
          this.sending.set(false);
          this.error.set(errorText(this.t(), e));
          this.store.refresh(); // the place may be taken
        },
      });
  }
}
