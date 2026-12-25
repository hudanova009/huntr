import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';
import { HuntrApi, LlmProfile } from '../../api/huntr-api';
import { AppStatus } from '../../core/app-status.service';
import { errorText } from '../../core/http-error.interceptor';
import { LanguageService } from '../../core/language.service';
import { ConfirmService } from '../../ui/confirm';
import { Empty } from '../../ui/empty';
import { Icon } from '../../ui/icon';
import { AiServiceForm } from './ai-service-form';

type Answer = 'waiting' | { ok: boolean; text: string };

@Component({
  selector: 'app-ai-services',
  imports: [Icon, Empty, AiServiceForm],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    @if (services(); as list) {
      @for (s of list; track s.id) {
        <article class="card">
          <div class="between">
            <div>
              <b>{{ s.name }}</b>
              @if (s.is_default) {
                <span class="pill ok">{{ t().config.ai.main }}</span>
              }
              <small>{{ s.model }} · {{ s.base_url }}</small>
              <small>{{ s.api_key_hint ? t().config.ai.key + ': ' + s.api_key_hint : t().config.ai.noKey }}</small>
            </div>
            <div class="row">
              <button type="button" class="secondary sm" [disabled]="answers()[s.id] === 'waiting'" (click)="test(s)">{{ t().config.ai.test }}</button>
              <button type="button" class="secondary sm" (click)="form.set({ service: s })"><app-icon name="pencil" [size]="14" /> {{ t().config.edit }}</button>
              <button type="button" class="ghost sm" (click)="remove(s)"><app-icon name="trash" [size]="14" /> {{ t().common.delete }}</button>
            </div>
          </div>
          @if (answers()[s.id]; as answer) {
            @if (answer === 'waiting') {
              <p class="notice"><span class="spinner"></span> {{ t().config.ai.testing }}</p>
            } @else {
              <p class="notice" [class.ok]="answer.ok" [class.bad]="!answer.ok" role="status">
                <app-icon [name]="answer.ok ? 'check' : 'alert'" /> <span>{{ answer.ok ? t().config.ai.works : t().config.ai.fails }} {{ answer.text }}</span>
              </p>
            }
          }
        </article>
      } @empty {
        <app-empty kind="scan" [title]="t().config.ai.none" [text]="t().config.ai.noneText">
          <button type="button" (click)="form.set({ service: null })"><app-icon name="plus" [size]="16" /> {{ t().config.ai.add }}</button>
        </app-empty>
      }
      @if (list.length) {
        <button type="button" class="add" (click)="form.set({ service: null })"><app-icon name="plus" [size]="16" /> {{ t().config.ai.add }}</button>
      }
    } @else if (failed()) {
      <p class="muted">{{ t().common.notLoaded }}</p>
    }

    @if (form(); as open) {
      <app-ai-service-form [service]="open.service" [others]="others()" (closed)="form.set(null)" (saved)="form.set(null); load()" />
    }
  `,
  styles: `
    .card {
      margin-bottom: 0.8rem;
      padding: 1rem 1.15rem;
    }
    b {
      margin-right: 0.45rem;
      color: var(--text-strong);
    }
    small {
      display: block;
      margin-top: 0.2rem;
      color: var(--muted);
      overflow-wrap: anywhere;
    }
    .notice {
      margin: 0.85rem 0 0;
      overflow-wrap: anywhere;
    }
    .add {
      margin-top: 0.4rem;
    }
  `,
})
export class AiServices {
  private readonly api = inject(HuntrApi);
  private readonly status = inject(AppStatus);
  private readonly confirm = inject(ConfirmService);
  protected readonly t = inject(LanguageService).t;

  protected readonly services = signal<LlmProfile[] | null>(null);
  protected readonly failed = signal(false);
  protected readonly answers = signal<Record<number, Answer | undefined>>({});
  protected readonly form = signal<{ service: LlmProfile | null } | null>(null);
  protected readonly others = computed(() => (this.services() ?? []).filter((s) => s.id !== this.form()?.service?.id).map((s) => s.name));

  constructor() {
    this.fetch();
  }

  /** After a change: the warning in the top bar depends on the services too. */
  protected load(): void {
    this.fetch();
    this.status.refresh();
  }

  private fetch(): void {
    this.api.listLlmProfiles().subscribe({
      next: ({ profiles }) => this.services.set(profiles),
      error: () => this.failed.set(true),
    });
  }

  protected test(s: LlmProfile): void {
    const show = (answer: Answer) => this.answers.update((all) => ({ ...all, [s.id]: answer }));
    show('waiting');
    this.api.testLlmProfile(s.id).subscribe({
      next: ({ reply }) => show({ ok: true, text: reply }),
      error: (e) => show({ ok: false, text: errorText(this.t(), e) }),
    });
  }

  protected async remove(s: LlmProfile): Promise<void> {
    const t = this.t();
    const yes = await this.confirm.ask({
      title: t.config.ai.removeTitle(s.name),
      message: t.config.ai.removeText,
      confirmLabel: t.common.delete,
      danger: true,
    });
    if (yes) this.api.deleteLlmProfile(s.id).subscribe(() => this.load());
  }
}
