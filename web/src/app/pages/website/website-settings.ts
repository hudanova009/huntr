import { NgTemplateOutlet } from '@angular/common';
import { HttpErrorResponse } from '@angular/common/http';
import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';
import { Router, RouterLink } from '@angular/router';
import { Observable, forkJoin, switchMap } from 'rxjs';
import { CredentialInput, HavenApi, LocalCodeConfig, SshTargetConfig, TaskCredential } from '../../api/haven-api';
import { ActiveScans } from '../../core/active-scans';
import { errorText } from '../../core/http-error.interceptor';
import { LanguageService } from '../../core/language.service';
import { WebsiteStore } from '../../core/website-store';
import { AccountFields, filledAccounts } from '../../ui/account-fields';
import { CodeSourceForm, codeSourcePayload, emptyCodeSource, fieldText } from '../../ui/code-source-form';
import { ConfirmService } from '../../ui/confirm';
import { Icon } from '../../ui/icon';
import { hasScheme, lines } from '../home/add-website';
import { AccessCheck } from './access-check';

type Part = 'site' | 'code' | 'accounts';

/** Everything about one website that is set once and used by all its scans. */
@Component({
  selector: 'app-website-settings',
  imports: [NgTemplateOutlet, RouterLink, Icon, CodeSourceForm, AccountFields, AccessCheck],
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: './website-settings.html',
  styleUrl: './website-settings.css',
})
export class WebsiteSettings {
  protected readonly store = inject(WebsiteStore);
  protected readonly api = inject(HavenApi);
  private readonly activeScans = inject(ActiveScans);
  private readonly confirm = inject(ConfirmService);
  private readonly router = inject(Router);
  protected readonly t = inject(LanguageService).t;
  protected readonly text = fieldText;

  // The page exists only while its website is loaded.
  private readonly site = this.store.website()!;
  private readonly id = this.site.id;

  protected readonly saving = signal<Part | null>(null);
  protected readonly saved = signal<Part | null>(null);
  protected readonly errors = signal<Partial<Record<Part, string>>>({});

  constructor() {
    this.loadCode();
    this.loadAccounts();
  }

  /** Runs one save, and shows its result in its own part of the page. */
  private save(part: Part, send: Observable<unknown>, after: () => void, failed?: (e: HttpErrorResponse) => void): void {
    if (this.saving()) return;
    this.saving.set(part);
    this.saved.set(null);
    this.fail(part, '');
    send.subscribe({
      next: () => {
        this.saving.set(null);
        this.saved.set(part);
        after();
      },
      error: (e: HttpErrorResponse) => {
        this.saving.set(null);
        this.fail(part, errorText(this.t(), e));
        failed?.(e);
      },
    });
  }

  protected problem(part: Part): string | undefined {
    return this.errors()[part];
  }

  private fail(part: Part, message: string): void {
    this.errors.update((all) => ({ ...all, [part]: message }));
  }

  // --- Website ---
  protected readonly name = signal(this.site.name);
  protected readonly url = signal(this.site.url);
  protected readonly extra = signal(this.site.extra_scope.join('\n'));
  protected readonly existing = signal<number | null>(null);

  protected saveSite(): void {
    this.existing.set(null);
    if (!hasScheme(this.url())) {
      this.saved.set(null);
      this.fail('site', this.t().add.needsScheme);
      return;
    }
    const change = { name: this.name().trim(), url: this.url().trim(), extra_scope: lines(this.extra()) };
    this.save(
      'site',
      this.api.updateWebsite(this.id, change),
      () => this.store.refresh(),
      (e) => this.existing.set(e.error?.website_id ?? null),
    );
  }

  protected retakePicture(): void {
    this.api.captureScreenshot(this.id).subscribe(() => this.store.refresh());
  }

  // --- Code source ---
  protected readonly source = signal(emptyCodeSource());
  protected readonly codeLoaded = signal(false);
  private readonly folder = signal<LocalCodeConfig | null>(null);
  protected readonly server = signal<SshTargetConfig | null>(null);

  private loadCode(): void {
    forkJoin([this.api.getWebsiteLocalCode(this.id), this.api.getWebsiteSsh(this.id)]).subscribe({
      next: ([{ local_code }, { ssh }]) => {
        this.folder.set(local_code);
        this.server.set(ssh);
        const empty = emptyCodeSource();
        this.source.set({
          kind: local_code ? 'local' : ssh ? 'ssh' : 'none',
          local: local_code ? { app_root_path: local_code.app_root_path, auto_git_branch: local_code.auto_git_branch } : empty.local,
          ssh: ssh
            ? {
                host: ssh.host,
                port: ssh.port,
                username: ssh.username,
                auth_type: ssh.auth_type,
                secret: '',
                app_root_path: ssh.app_root_path,
                auto_git_branch: ssh.auto_git_branch,
              }
            : empty.ssh,
        });
        this.codeLoaded.set(true);
      },
      error: (e) => this.fail('code', errorText(this.t(), e)),
    });
  }

  protected async saveCode(): Promise<void> {
    const { local_code, ssh } = codeSourcePayload(this.source());
    let send: Observable<unknown>;
    if (local_code) {
      send = this.api.saveWebsiteLocalCode(this.id, local_code);
    } else if (ssh) {
      // A folder always wins over a server, so it goes, but only once the server is saved.
      send = this.api.saveWebsiteSsh(this.id, ssh).pipe(switchMap(() => this.api.deleteWebsiteLocalCode(this.id)));
    } else {
      if (this.folder() || this.server()) {
        const t = this.t();
        const yes = await this.confirm.ask({
          title: t.settings.removeCodeTitle,
          message: t.settings.removeCodeText,
          confirmLabel: t.common.delete,
          danger: true,
        });
        if (!yes) return;
      }
      send = this.api.deleteWebsiteLocalCode(this.id).pipe(switchMap(() => this.api.deleteWebsiteSsh(this.id)));
    }
    this.save('code', send, () => {
      this.loadCode();
      this.store.refresh();
    });
  }

  // --- Test accounts ---
  protected readonly accounts = signal<TaskCredential[]>([]);
  protected readonly added = signal<CredentialInput[]>([]);
  /** The comparison needs a header or cookie, because it does not log in. */
  protected readonly comparable = computed(() => this.accounts().filter((a) => a.has_auth_header || a.has_cookies).length);

  private loadAccounts(): void {
    this.api.listWebsiteCredentials(this.id).subscribe({
      next: ({ credentials }) => this.accounts.set(credentials),
      error: (e) => this.fail('accounts', errorText(this.t(), e)),
    });
  }

  /** One by one, so what was saved leaves the form even if a later one fails. */
  protected saveAccounts(): void {
    const [first, ...rest] = filledAccounts(this.added());
    if (!first) {
      this.added.set([]);
      return;
    }
    this.save('accounts', this.api.addWebsiteCredential(this.id, first), () => {
      this.added.set(rest);
      this.loadAccounts();
      if (rest.length) this.saveAccounts();
    });
  }

  protected async removeAccount(account: TaskCredential): Promise<void> {
    const t = this.t();
    const yes = await this.confirm.ask({
      title: t.settings.removeAccountTitle(account.role_label || account.username),
      message: t.settings.removeAccountText,
      confirmLabel: t.common.delete,
      danger: true,
    });
    if (yes) this.api.deleteCredential(account.id).subscribe(() => this.loadAccounts());
  }

  // --- Delete ---
  protected async removeWebsite(): Promise<void> {
    const t = this.t();
    const yes = await this.confirm.ask({
      title: t.settings.removeTitle(this.store.website()!.name),
      message: t.settings.removeText(this.store.scans().length),
      confirmLabel: t.settings.remove,
      danger: true,
    });
    if (!yes) return;
    this.api.deleteWebsite(this.id).subscribe(() => {
      this.activeScans.refresh();
      this.router.navigate(['/']);
    });
  }
}
