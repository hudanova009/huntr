import { ChangeDetectionStrategy, Component, inject, model } from '@angular/core';
import { CredentialInput } from '../api/haven-api';
import { LanguageService } from '../core/language.service';
import { fieldText } from './code-source-form';
import { Icon } from './icon';

/** What was typed, without empty fields and without rows left entirely empty. */
export function filledAccounts(accounts: CredentialInput[]): CredentialInput[] {
  return accounts
    .map((a) => Object.fromEntries(Object.entries(a).filter(([, v]) => v?.trim())))
    .filter((a) => Object.keys(a).length)
    .map((a) => ({ role_label: '', ...a }));
}

/** Test accounts HAVEN may log in with. */
@Component({
  selector: 'app-account-fields',
  imports: [Icon],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    @for (account of accounts(); track $index) {
      <fieldset>
        <div class="fields">
          <label>
            {{ t().account.role }}
            <input name="role" [value]="account.role_label" placeholder="Admin" (input)="change($index, 'role_label', $event)" />
          </label>
          <label>
            {{ t().account.username }}
            <input name="username" [value]="account.username ?? ''" autocomplete="off" spellcheck="false" (input)="change($index, 'username', $event)" />
          </label>
          <label>
            {{ t().account.password }}
            <input name="password" type="password" autocomplete="new-password" [value]="account.password ?? ''" (input)="change($index, 'password', $event)" />
          </label>
          <button type="button" class="ghost icon" [attr.aria-label]="t().account.remove" [title]="t().account.remove" (click)="remove($index)">
            <app-icon name="trash" [size]="16" />
          </button>
        </div>
        <details>
          <summary>{{ t().common.advanced }}</summary>
          <div class="fields">
            <label class="wide">
              {{ t().account.loginUrl }}
              <input name="login-url" [value]="account.login_url ?? ''" placeholder="http://…/login" spellcheck="false" (input)="change($index, 'login_url', $event)" />
            </label>
            <label class="wide">
              {{ t().account.header }}
              <input name="header" [value]="account.auth_header ?? ''" placeholder="Bearer …" autocomplete="off" spellcheck="false" (input)="change($index, 'auth_header', $event)" />
            </label>
            <label class="wide">
              Cookie
              <input name="cookies" [value]="account.cookies ?? ''" placeholder="session=…" autocomplete="off" spellcheck="false" (input)="change($index, 'cookies', $event)" />
            </label>
            <label class="wide">
              {{ t().account.notes }}
              <input name="notes" [value]="account.notes ?? ''" (input)="change($index, 'notes', $event)" />
            </label>
          </div>
        </details>
      </fieldset>
    }
    <button type="button" class="secondary sm" (click)="add()"><app-icon name="plus" [size]="14" /> {{ t().account.add }}</button>
  `,
  styles: `
    fieldset {
      margin: 0 0 0.8rem;
      padding: 0.85rem 0.95rem 0.6rem;
      border: 1px solid var(--border);
      border-radius: 12px;
    }
    .fields {
      display: flex;
      flex-wrap: wrap;
      align-items: flex-end;
      gap: 0 0.65rem;
    }
    label {
      flex: 1 1 150px;
    }
    label.wide {
      flex-basis: 240px;
    }
    .fields > button {
      margin-bottom: 0.95rem;
    }
  `,
})
export class AccountFields {
  protected readonly t = inject(LanguageService).t;
  readonly accounts = model.required<CredentialInput[]>();

  protected add(): void {
    this.accounts.set([...this.accounts(), { role_label: '' }]);
  }

  protected remove(index: number): void {
    this.accounts.set(this.accounts().filter((_, i) => i !== index));
  }

  protected change(index: number, key: keyof CredentialInput, event: Event): void {
    const value = fieldText(event);
    this.accounts.set(this.accounts().map((a, i) => (i === index ? { ...a, [key]: value } : a)));
  }
}
