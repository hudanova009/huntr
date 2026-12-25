import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';
import { HuntrApi, SkillRecord } from '../../api/huntr-api';
import { errorText } from '../../core/http-error.interceptor';
import { LanguageService } from '../../core/language.service';
import { fieldText } from '../../ui/code-source-form';
import { ConfirmService } from '../../ui/confirm';
import { Dialog } from '../../ui/dialog';
import { Icon } from '../../ui/icon';
import { freeName } from './free-name';

/** What the form holds; `id` is null for a new playbook. */
interface Draft {
  id: number | null;
  name: string;
  category: string;
  content: string;
  enabled: boolean;
}

/** Testing instructions the AI reads while it works. */
@Component({
  selector: 'app-playbooks',
  imports: [Icon, Dialog],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    @if (playbooks(); as all) {
      <div class="between tools">
        <select name="category" [attr.aria-label]="t().config.playbooks.category" (change)="category.set(text($event))">
          <option value="" [selected]="!category()">{{ t().config.playbooks.all }} ({{ all.length }})</option>
          @for (c of categories(); track c) {
            <option [value]="c" [selected]="c === category()">{{ c }}</option>
          }
        </select>
        <button type="button" (click)="edit(null)"><app-icon name="plus" [size]="16" /> {{ t().config.playbooks.add }}</button>
      </div>
      @for (p of shown(); track p.id) {
        <article class="card between" [class.off]="!p.enabled">
          <div class="what">
            <b>{{ p.name }}</b>
            <small>{{ p.category }} · {{ p.is_builtin ? t().config.playbooks.builtin : t().config.playbooks.own }} · {{ p.enabled ? t().config.playbooks.on : t().config.playbooks.off }}</small>
          </div>
          <div class="row">
            <button type="button" class="secondary sm" [disabled]="busy().has(p.id)" (click)="toggle(p)">{{ p.enabled ? t().config.playbooks.turnOff : t().config.playbooks.turnOn }}</button>
            <button type="button" class="secondary sm" (click)="edit(p)"><app-icon name="pencil" [size]="14" /> {{ t().config.edit }}</button>
            <button type="button" class="ghost sm" (click)="remove(p)"><app-icon name="trash" [size]="14" /> {{ t().common.delete }}</button>
          </div>
        </article>
      }
    }

    @if (draft(); as d) {
      <app-dialog [wide]="true" [title]="d.id === null ? t().config.playbooks.add : d.name" (closed)="draft.set(null)">
        <form novalidate (submit)="$event.preventDefault(); save(d)">
          <div class="pair">
            <label>
              {{ t().config.playbooks.name }}
              <input name="playbook-name" [value]="d.name" (input)="change({ name: text($event) })" />
            </label>
            <label>
              {{ t().config.playbooks.category }}
              <input name="playbook-category" list="playbook-categories" [value]="d.category" (input)="change({ category: text($event) })" />
              <datalist id="playbook-categories">
                @for (c of categories(); track c) {
                  <option [value]="c"></option>
                }
              </datalist>
            </label>
          </div>
          <label>
            {{ t().config.playbooks.content }}
            <textarea name="playbook-content" rows="16" [value]="d.content" (input)="change({ content: text($event) })"></textarea>
          </label>
          @if (error()) {
            <p class="notice bad" role="alert"><app-icon name="alert" /> {{ error() }}</p>
          }
          <div class="row end">
            <button type="button" class="secondary" (click)="draft.set(null)">{{ t().common.cancel }}</button>
            <button type="submit" [disabled]="saving()">{{ t().common.save }}</button>
          </div>
        </form>
      </app-dialog>
    }
  `,
  styles: `
    .tools {
      margin-bottom: 0.9rem;
    }
    .tools select {
      width: auto;
      margin: 0;
    }
    .card {
      margin-bottom: 0.6rem;
      padding: 0.8rem 1.1rem;
    }
    .off .what {
      opacity: 0.6;
    }
    .what {
      flex: 1 1 260px;
    }
    small {
      display: block;
      color: var(--muted);
    }
    .pair {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(230px, 1fr));
      gap: 0 0.8rem;
    }
  `,
})
export class Playbooks {
  private readonly api = inject(HuntrApi);
  private readonly confirm = inject(ConfirmService);
  protected readonly t = inject(LanguageService).t;
  protected readonly text = fieldText;

  protected readonly playbooks = signal<SkillRecord[] | null>(null);
  protected readonly category = signal('');
  protected readonly categories = computed(() => [...new Set((this.playbooks() ?? []).map((p) => p.category))].sort());
  protected readonly shown = computed(() => (this.playbooks() ?? []).filter((p) => !this.category() || p.category === this.category()));
  protected readonly busy = signal<ReadonlySet<number>>(new Set());
  protected readonly draft = signal<Draft | null>(null);
  protected readonly saving = signal(false);
  protected readonly error = signal('');

  constructor() {
    this.load();
  }

  private load(): void {
    this.api.listSkills().subscribe({
      next: ({ skills }) => {
        this.playbooks.set(skills);
        if (!this.categories().includes(this.category())) this.category.set('');
      },
      error: () => undefined, // shown as a notification
    });
  }

  protected toggle(p: SkillRecord): void {
    if (this.busy().has(p.id)) return;
    this.busy.update((all) => new Set(all).add(p.id));
    const done = () => {
      this.busy.update((all) => new Set([...all].filter((id) => id !== p.id)));
      this.load();
    };
    const { name, category, content, enabled } = p;
    this.api.updateSkill(p.id, { name, category, content, enabled: !enabled }).subscribe({ next: done, error: done });
  }

  protected edit(p: SkillRecord | null): void {
    this.error.set('');
    this.draft.set(p ? { id: p.id, name: p.name, category: p.category, content: p.content, enabled: p.enabled } : { id: null, name: '', category: 'Custom', content: this.t().config.playbooks.example, enabled: true });
  }

  protected change(part: Partial<Draft>): void {
    this.draft.update((d) => d && { ...d, ...part });
  }

  protected save(d: Draft): void {
    if (this.saving()) return;
    const input = { name: d.name.trim(), category: d.category.trim() || 'Custom', content: d.content, enabled: d.enabled };
    if (!input.name || !input.content.trim()) return this.error.set(this.t().config.playbooks.incomplete);
    this.error.set('');
    this.saving.set(true);
    (d.id === null ? this.api.createSkill({ ...input, slug: this.freeSlug(input.name) }) : this.api.updateSkill(d.id, input)).subscribe({
      next: () => {
        this.saving.set(false);
        this.draft.set(null);
        this.load();
      },
      error: (e) => {
        this.saving.set(false);
        this.error.set(errorText(this.t(), e));
      },
    });
  }

  private freeSlug(name: string): string {
    const slug = name
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, '-')
      .replace(/^-|-$/g, '');
    return freeName(slug || 'playbook', (this.playbooks() ?? []).map((p) => p.slug));
  }

  protected async remove(p: SkillRecord): Promise<void> {
    const t = this.t();
    const yes = await this.confirm.ask({
      title: t.config.playbooks.removeTitle(p.name),
      message: t.config.playbooks.removeText,
      confirmLabel: t.common.delete,
      danger: true,
    });
    if (yes) this.api.deleteSkill(p.id).subscribe(() => this.load());
  }
}
