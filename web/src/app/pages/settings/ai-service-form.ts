import { ChangeDetectionStrategy, Component, OnInit, inject, input, output, signal } from '@angular/core';
import { HavenApi, LlmProfile, LlmProfileInput } from '../../api/haven-api';
import { errorText } from '../../core/http-error.interceptor';
import { LanguageService } from '../../core/language.service';
import { fieldChecked, fieldText } from '../../ui/code-source-form';
import { Dialog } from '../../ui/dialog';
import { Icon } from '../../ui/icon';
import { freeName } from './free-name';

type Provider = 'groq' | 'gemini' | 'openrouter' | 'ollama' | 'anthropic' | 'other';

const PROVIDERS: Record<Provider, Pick<LlmProfileInput, 'name' | 'format' | 'base_url' | 'model'>> = {
  ollama: { name: 'local-ollama', format: 'ollama', base_url: 'http://127.0.0.1:11434/v1', model: 'gemma4:e2b-it-qat' },
  groq: { name: 'groq-free', format: 'openai', base_url: 'https://api.groq.com/openai/v1', model: 'openai/gpt-oss-120b' },
  gemini: { name: 'gemini-free', format: 'openai', base_url: 'https://generativelanguage.googleapis.com/v1beta/openai', model: 'gemini-2.5-flash' },
  openrouter: { name: 'openrouter-free', format: 'openai', base_url: 'https://openrouter.ai/api/v1', model: 'qwen/qwen3-coder:free' },
  anthropic: { name: 'anthropic', format: 'anthropic', base_url: 'https://api.anthropic.com', model: 'claude-sonnet-5-6' },
  other: { name: 'ai-lokal', format: 'openai', base_url: 'http://127.0.0.1:1234/v1', model: '' },
};

@Component({
  selector: 'app-ai-service-form',
  imports: [Dialog, Icon],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <app-dialog [wide]="true" [title]="service() ? t().config.ai.editTitle : t().config.ai.add" (closed)="closed.emit()">
      <form novalidate (submit)="$event.preventDefault(); save()">
        @if (!service()) {
          <div class="providers">
            @for (p of providers; track p) {
              <button type="button" class="select-card" [class.selected]="provider() === p" [attr.aria-pressed]="provider() === p" (click)="pick(p)">
                <b>{{ t().config.ai.providers[p].title }}</b>
                <small>{{ t().config.ai.providers[p].hint }}</small>
              </button>
            }
          </div>
        }
        <div class="pair">
          <label>
            {{ t().config.ai.name }}
            <input name="service-name" [value]="value().name" spellcheck="false" (input)="change({ name: text($event) })" />
          </label>
          <label>
            {{ t().config.ai.address }}
            <input name="base-url" type="url" [value]="value().base_url" spellcheck="false" (input)="change({ base_url: text($event) })" />
          </label>
        </div>
        @if (value().format !== 'ollama') {
          <label>
            {{ t().config.ai.key }}
            <input name="key" type="password" autocomplete="new-password" [value]="value().api_key" [placeholder]="service()?.api_key_hint ? t().config.ai.keepKey : ''" (input)="change({ api_key: text($event) })" />
          </label>
          <p class="hint-text">{{ t().config.ai.keyHint }}</p>
        }
        <label>
          {{ t().config.ai.model }}
          <input name="model" [value]="value().model" spellcheck="false" (input)="change({ model: text($event) })" />
        </label>
        <div class="row models">
          <button type="button" class="secondary sm" [disabled]="fetching()" (click)="fetchModels()">
            @if (fetching()) {
              <span class="spinner"></span>
            }
            {{ t().config.ai.fetchModels }}
          </button>
          @if (models(); as list) {
            @if (list.length) {
              <select name="models" [attr.aria-label]="t().config.ai.pickModel" (change)="change({ model: text($event) })">
                <option value="" disabled [selected]="!list.includes(value().model)">{{ t().config.ai.pickModel }} ({{ list.length }})</option>
                @for (m of list; track m) {
                  <option [value]="m" [selected]="m === value().model">{{ m }}</option>
                }
              </select>
            } @else {
              <span class="muted">{{ t().config.ai.noModels }}</span>
            }
          }
        </div>
        <label class="check">
          <input name="main" type="checkbox" [checked]="value().is_default" (change)="change({ is_default: checked($event) })" />
          {{ t().config.ai.useAsMain }}
        </label>
        <details>
          <summary>{{ t().common.advanced }}</summary>
          <div class="pair">
            <label>
              {{ t().config.ai.format }}
              <select name="format" (change)="change({ format: text($event) })">
                @for (f of formats; track f.value) {
                  <option [value]="f.value" [selected]="f.value === value().format">{{ f.label }}</option>
                }
              </select>
            </label>
            <label>
              {{ t().config.ai.priority }}
              <input name="priority" type="number" [value]="value().priority" (input)="change({ priority: +text($event) })" />
            </label>
          </div>
          <p class="hint-text">{{ t().config.ai.priorityHint }}</p>
        </details>

        @if (error()) {
          <p class="notice bad" role="alert"><app-icon name="alert" /> <span>{{ error() }}</span></p>
        }
        <div class="row end">
          <button type="button" class="secondary" (click)="closed.emit()">{{ t().common.cancel }}</button>
          <button type="submit" [disabled]="saving()">{{ t().common.save }}</button>
        </div>
      </form>
    </app-dialog>
  `,
  styles: `
    .providers {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(185px, 1fr));
      gap: 0.55rem;
      margin-bottom: 1.1rem;
    }
    .providers small {
      color: var(--muted);
      font-weight: 400;
      line-height: 1.4;
    }
    .pair {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(230px, 1fr));
      gap: 0 0.8rem;
    }
    .models {
      margin: -0.2rem 0 1rem;
    }
    .models select {
      flex: 1;
      min-width: 200px;
      margin: 0;
    }
    .notice {
      overflow-wrap: anywhere;
    }
  `,
})
export class AiServiceForm implements OnInit {
  private readonly api = inject(HavenApi);
  protected readonly t = inject(LanguageService).t;

  /** The service to change; null adds a new one. */
  readonly service = input.required<LlmProfile | null>();
  /** Names used by the other services. */
  readonly others = input.required<string[]>();
  readonly saved = output<void>();
  readonly closed = output<void>();

  protected readonly text = fieldText;
  protected readonly checked = fieldChecked;
  protected readonly providers = Object.keys(PROVIDERS) as Provider[];
  protected readonly formats = [
    { value: 'openai', label: 'OpenAI Chat Completions' },
    { value: 'openai-responses', label: 'OpenAI Responses' },
    { value: 'anthropic', label: 'Anthropic' },
    { value: 'ollama', label: 'Ollama' },
  ];

  protected readonly provider = signal<Provider | null>(null);
  protected readonly value = signal<LlmProfileInput>({ ...PROVIDERS.ollama, api_key: '', priority: 100, is_default: false });
  protected readonly models = signal<string[] | null>(null);
  protected readonly fetching = signal(false);
  protected readonly saving = signal(false);
  protected readonly error = signal('');

  ngOnInit(): void {
    const s = this.service();
    if (s) {
      const { name, format, base_url, model, priority, is_default, context_window_k, max_tokens } = s;
      this.value.set({ name, format, base_url, model, priority, is_default, context_window_k, max_tokens, api_key: '' });
    } else {
      this.pick('ollama');
      this.change({ is_default: !this.others().length });
    }
  }

  protected change(part: Partial<LlmProfileInput>): void {
    this.value.update((v) => ({ ...v, ...part }));
  }

  /** A typed key belongs to the provider it was typed for. */
  protected pick(provider: Provider): void {
    const preset = PROVIDERS[provider];
    this.provider.set(provider);
    this.models.set(null);
    this.error.set('');
    this.change({ ...preset, name: freeName(preset.name, this.others()), api_key: '' });
  }

  protected fetchModels(): void {
    const { format, base_url, api_key } = this.value();
    this.fetching.set(true);
    this.error.set('');
    // The saved key is found by the name the service has now, not by the one being typed.
    this.api.fetchLlmModels({ format, base_url: base_url.trim(), api_key: api_key.trim(), profile_name: this.service()?.name }).subscribe({
      next: ({ models }) => {
        this.fetching.set(false);
        this.models.set(models);
      },
      error: (e) => {
        this.fetching.set(false);
        this.error.set(errorText(this.t(), e));
      },
    });
  }

  protected save(): void {
    if (this.saving()) return;
    const v = this.value();
    const input = {
      ...v,
      name: v.name.trim(),
      base_url: v.base_url.trim(),
      model: v.model.trim(),
      api_key: v.format === 'ollama' ? '' : v.api_key.trim(),
    };
    const t = this.t().config.ai;
    if (!input.name || !input.base_url || !input.model) return this.error.set(t.incomplete);
    if (this.others().includes(input.name)) return this.error.set(t.nameTaken(input.name));
    this.error.set('');
    this.saving.set(true);
    const s = this.service();
    (s ? this.api.updateLlmProfile(s.id, input) : this.api.upsertLlmProfile(input)).subscribe({
      next: () => this.saved.emit(),
      error: (e) => {
        this.saving.set(false);
        this.error.set(errorText(this.t(), e));
      },
    });
  }
}
