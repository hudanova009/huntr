import { ChangeDetectionStrategy, Component, inject, signal } from '@angular/core';
import { Lang, LanguageService } from '../../core/language.service';
import { Icon } from '../../ui/icon';

@Component({
  selector: 'app-language-choice',
  imports: [Icon],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <div class="choices" role="group">
      @for (item of languages; track item.lang) {
        <button type="button" class="select-card" [class.selected]="language.lang() === item.lang" [attr.aria-pressed]="language.lang() === item.lang" [disabled]="saving()" (click)="choose(item.lang)">
          <b>{{ item.name }}</b>
          @if (language.lang() === item.lang) {
            <app-icon name="check" [size]="16" />
          }
        </button>
      }
    </div>
    <p class="notice info"><app-icon name="info" /> {{ language.t().config.languageNote }}</p>
  `,
  styles: `
    .choices {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(210px, 280px));
      gap: 0.8rem;
      margin-bottom: 1.1rem;
    }
    .select-card {
      flex-direction: row;
      justify-content: space-between;
      padding: 1.1rem;
    }
    .notice {
      max-width: 70ch;
      align-items: flex-start;
      padding-inline: 0;
      color: var(--muted);
    }
  `,
})
export class LanguageChoice {
  protected readonly language = inject(LanguageService);
  /** Each language by its own name, so everyone can find theirs. */
  protected readonly languages: { lang: Lang; name: string }[] = [
    { lang: 'id', name: 'Bahasa Indonesia' },
    { lang: 'en', name: 'English' },
  ];
  protected readonly saving = signal(false);

  protected choose(lang: Lang): void {
    if (this.saving() || lang === this.language.lang()) return;
    this.saving.set(true);
    const done = () => this.saving.set(false);
    this.language.use(lang).subscribe({ next: done, error: done });
  }
}
