import { ChangeDetectionStrategy, Component, inject, input, model, signal } from '@angular/core';
import { HavenApi, LocalCodeInput, SshInput } from '../api/haven-api';
import { errorText } from '../core/http-error.interceptor';
import { LanguageService } from '../core/language.service';
import { Icon, IconName } from './icon';

type Kind = 'local' | 'ssh' | 'none';

/** Both forms keep what was typed; only the chosen kind is sent. */
export interface CodeSourceValue {
  kind: Kind;
  local: LocalCodeInput;
  ssh: SshInput;
}

export const emptyCodeSource = (): CodeSourceValue => ({
  kind: 'none',
  local: { app_root_path: '', auto_git_branch: false },
  ssh: {
    host: '',
    port: 22,
    username: '',
    auth_type: 'password',
    secret: '',
    app_root_path: '',
    auto_git_branch: false,
  },
});

export function codeSourcePayload(v: CodeSourceValue): { local_code?: LocalCodeInput; ssh?: SshInput } {
  if (v.kind === 'local') return { local_code: { ...v.local, app_root_path: v.local.app_root_path.trim() } };
  if (v.kind === 'ssh') return { ssh: v.ssh };
  return {};
}

export const fieldText = (event: Event) => (event.target as HTMLInputElement).value;
export const fieldChecked = (event: Event) => (event.target as HTMLInputElement).checked;

/** Where the website's code lives: a folder on this computer, a server, or not yet known. */
@Component({
  selector: 'app-code-source-form',
  imports: [Icon],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <div class="choices">
      @for (kind of kinds; track kind.name) {
        <button
          type="button"
          class="select-card"
          [class.selected]="value().kind === kind.name"
          [attr.aria-pressed]="value().kind === kind.name"
          (click)="change({ kind: kind.name })"
        >
          <b><app-icon [name]="kind.icon" [size]="16" /> {{ t().code[kind.name].title }}</b>
          <small>{{ t().code[kind.name].hint }}</small>
        </button>
      }
    </div>

    @if (value().kind === 'local') {
      <label>
        {{ t().code.folder }}
        <input name="folder" [value]="value().local.app_root_path" placeholder="D:/proyek/website" spellcheck="false" (input)="local({ app_root_path: text($event) })" />
      </label>
      <label class="check">
        <input type="checkbox" [checked]="value().local.auto_git_branch" (change)="local({ auto_git_branch: checked($event) })" />
        {{ t().code.gitBranch }}
      </label>
    }

    @if (value().kind === 'ssh') {
      <div class="fields">
        <label class="grow">
          {{ t().code.host }}
          <input name="host" [value]="value().ssh.host" placeholder="10.0.0.5" spellcheck="false" (input)="ssh({ host: text($event) })" />
        </label>
        <label class="port">
          {{ t().code.port }}
          <input name="port" type="number" min="1" max="65535" [value]="value().ssh.port" (input)="ssh({ port: +text($event) })" />
        </label>
        <label class="grow">
          {{ t().code.username }}
          <input name="ssh-user" [value]="value().ssh.username" autocomplete="off" spellcheck="false" (input)="ssh({ username: text($event) })" />
        </label>
        <label class="grow">
          {{ t().code.loginWith }}
          <select [value]="value().ssh.auth_type" (change)="ssh({ auth_type: text($event) })">
            <option value="password">{{ t().code.password }}</option>
            <option value="private_key">{{ t().code.privateKey }}</option>
          </select>
        </label>
      </div>
      <label>
        {{ value().ssh.auth_type === 'password' ? t().code.password : t().code.privateKey }}
        @if (value().ssh.auth_type === 'password') {
          <input name="secret" type="password" autocomplete="new-password" [value]="value().ssh.secret" [placeholder]="hasSavedSecret() ? t().code.savedSecret : ''" (input)="ssh({ secret: text($event) })" />
        } @else {
          <textarea name="secret" rows="4" spellcheck="false" [value]="value().ssh.secret" [placeholder]="hasSavedSecret() ? t().code.savedSecret : '-----BEGIN OPENSSH PRIVATE KEY-----'" (input)="ssh({ secret: text($event) })"></textarea>
        }
      </label>
      <label>
        {{ t().code.remoteFolder }}
        <input name="remote-folder" [value]="value().ssh.app_root_path" placeholder="/var/www/website" spellcheck="false" (input)="ssh({ app_root_path: text($event) })" />
      </label>
      <label class="check">
        <input type="checkbox" [checked]="value().ssh.auto_git_branch" (change)="ssh({ auto_git_branch: checked($event) })" />
        {{ t().code.gitBranch }}
      </label>
    }

    @if (value().kind !== 'none') {
      <button type="button" class="secondary sm" [disabled]="checking()" (click)="check()">
        @if (checking()) {
          <span class="spinner"></span>
        }
        {{ t().code.check }}
      </button>
      @if (result(); as r) {
        <div class="notice" [class.ok]="r.ok" [class.bad]="!r.ok" role="status">
          <app-icon [name]="r.ok ? 'check' : 'alert'" />
          <div>
            {{ r.message }}
            @if (r.entries.length) {
              <div class="entries">
                @for (entry of r.entries; track entry) {
                  <code>{{ entry }}</code>
                }
              </div>
            }
          </div>
        </div>
      }
    }
  `,
  styles: `
    .choices {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
      gap: 0.6rem;
      margin-bottom: 0.9rem;
    }
    .select-card b {
      display: flex;
      align-items: center;
      gap: 0.45rem;
    }
    .select-card small {
      color: var(--muted);
      font-weight: 400;
      line-height: 1.4;
    }
    .fields {
      display: flex;
      flex-wrap: wrap;
      gap: 0 0.7rem;
    }
    .grow {
      flex: 1 1 190px;
    }
    .port {
      flex: 0 0 96px;
    }
    .notice {
      align-items: flex-start;
      margin: 0.75rem 0 0;
    }
    .entries {
      display: flex;
      flex-wrap: wrap;
      gap: 0.3rem 0.8rem;
      margin-top: 0.3rem;
      font-size: 0.78rem;
    }
  `,
})
export class CodeSourceForm {
  private readonly api = inject(HavenApi);
  protected readonly t = inject(LanguageService).t;

  readonly value = model.required<CodeSourceValue>();
  readonly websiteId = input<number>();
  readonly hasSavedSecret = input(false);

  protected readonly kinds: { name: Kind; icon: IconName }[] = [
    { name: 'local', icon: 'folder' },
    { name: 'ssh', icon: 'server' },
    { name: 'none', icon: 'clock' },
  ];
  protected readonly text = fieldText;
  protected readonly checked = fieldChecked;
  protected readonly checking = signal(false);
  protected readonly result = signal<{ ok: boolean; message: string; entries: string[] } | null>(null);
  private edits = 0;

  protected change(part: Partial<CodeSourceValue>): void {
    this.edits++;
    this.result.set(null);
    this.checking.set(false);
    this.value.set({ ...this.value(), ...part });
  }

  protected local(part: Partial<LocalCodeInput>): void {
    this.change({ local: { ...this.value().local, ...part } });
  }

  protected ssh(part: Partial<SshInput>): void {
    this.change({ ssh: { ...this.value().ssh, ...part } });
  }

  protected check(): void {
    const asked = ++this.edits;
    const show = (result: { ok: boolean; message: string; entries: string[] }) => {
      if (asked !== this.edits) return; // the form changed while waiting
      this.checking.set(false);
      this.result.set(result);
    };
    this.checking.set(true);
    this.api.checkCodeSource({ website_id: this.websiteId(), ...codeSourcePayload(this.value()) }).subscribe({
      next: show,
      error: (e) => show({ ok: false, message: errorText(this.t(), e), entries: [] }),
    });
  }
}
