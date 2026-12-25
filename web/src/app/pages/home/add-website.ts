import { HttpErrorResponse } from '@angular/common/http';
import { ChangeDetectionStrategy, Component, inject, output, signal } from '@angular/core';
import { RouterLink } from '@angular/router';
import { CredentialInput, HavenApi, WebsiteSummary } from '../../api/haven-api';
import { errorText } from '../../core/http-error.interceptor';
import { LanguageService } from '../../core/language.service';
import { AccountFields, filledAccounts } from '../../ui/account-fields';
import { CodeSourceForm, codeSourcePayload, emptyCodeSource, fieldText } from '../../ui/code-source-form';
import { Dialog } from '../../ui/dialog';
import { Icon } from '../../ui/icon';

export const hasScheme = (url: string) => /^https?:\/\/\S+$/i.test(url.trim());
export const lines = (text: string) => text.split('\n').map((l) => l.trim()).filter(Boolean);

@Component({
  selector: 'app-add-website',
  imports: [RouterLink, Dialog, Icon, CodeSourceForm, AccountFields],
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: './add-website.html',
  styles: `
    section {
      padding: 1.1rem 0 1rem;
      border-top: 1px solid var(--border);
    }
    section:first-of-type {
      padding-top: 0.2rem;
      border-top: 0;
    }
    h3 {
      display: flex;
      align-items: center;
      gap: 0.5rem;
      margin-bottom: 0.2rem;
      font-size: 0.98rem;
    }
    section > p {
      margin: 0 0 0.85rem;
      font-size: 0.84rem;
    }
    .pair {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(230px, 1fr));
      gap: 0 0.8rem;
    }
  `,
})
export class AddWebsite {
  private readonly api = inject(HavenApi);
  protected readonly t = inject(LanguageService).t;

  readonly saved = output<WebsiteSummary>();
  readonly closed = output<void>();

  protected readonly text = fieldText;
  protected readonly name = signal('');
  protected readonly url = signal('');
  protected readonly extra = signal('');
  protected readonly source = signal(emptyCodeSource());
  protected readonly accounts = signal<CredentialInput[]>([]);

  protected readonly saving = signal(false);
  protected readonly error = signal('');
  /** The website that already uses this address. */
  protected readonly existing = signal<number | null>(null);

  protected save(): void {
    if (this.saving()) return;
    this.existing.set(null);
    if (!hasScheme(this.url())) {
      this.error.set(this.t().add.needsScheme);
      return;
    }
    this.error.set('');
    this.saving.set(true);
    this.api
      .createWebsite({
        name: this.name().trim(),
        url: this.url().trim(),
        extra_scope: lines(this.extra()),
        ...codeSourcePayload(this.source()),
        credentials: filledAccounts(this.accounts()),
      })
      .subscribe({
        next: ({ website }) => this.saved.emit(website),
        error: (e: HttpErrorResponse) => {
          this.saving.set(false);
          this.error.set(errorText(this.t(), e));
          this.existing.set(e.error?.website_id ?? null);
        },
      });
  }
}
