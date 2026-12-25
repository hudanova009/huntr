import { ChangeDetectionStrategy, Component, computed, inject } from '@angular/core';
import { RouterLink } from '@angular/router';
import { AppStatus } from '../core/app-status.service';
import { LanguageService } from '../core/language.service';
import { ThemeService } from '../core/theme.service';
import { ActiveScansMenu } from './active-scans-menu';
import { Icon } from './icon';

/** Top of every page; breadcrumbs go inside. */
@Component({
  selector: 'app-topbar',
  imports: [RouterLink, ActiveScansMenu, Icon],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <header>
      <a class="brand" routerLink="/" [attr.aria-label]="'HAVEN, ' + t().topbar.home">
        <span class="mark">
          <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" stroke-linecap="round" aria-hidden="true">
            <path d="M12 2.5 L4.5 6 v5 c0 4.3 2.6 8 7.5 9.5 4.9-1.5 7.5-5.2 7.5-9.5 V6 Z" />
            <circle cx="12" cy="11" r="3" />
            <path d="M12 5.5 V7 M12 15 V16.5 M6.5 11 H8 M16 11 H17.5" />
          </svg>
        </span>
        <span class="name">HAVEN</span>
      </a>
      <div class="crumbs"><ng-content /></div>
      @if (aiMissing()) {
        <a class="ai-missing" routerLink="/pengaturan" [queryParams]="{ tab: 'ai' }">
          <app-icon name="alert" [size]="15" /> <span>{{ t().topbar.aiMissing }}</span>
        </a>
      }
      <app-active-scans-menu />
      <button
        type="button"
        class="theme-btn ghost icon"
        [attr.aria-label]="dark() ? t().topbar.toLight : t().topbar.toDark"
        [title]="dark() ? t().topbar.toLight : t().topbar.toDark"
        (click)="theme.toggle()"
      >
        <app-icon [name]="dark() ? 'sun' : 'moon'" />
      </button>
      <a class="btn secondary sm settings" routerLink="/pengaturan" [title]="t().topbar.settings">
        <app-icon name="settings" [size]="16" /> <span>{{ t().topbar.settings }}</span>
      </a>
    </header>
  `,
  styles: `
    :host {
      position: sticky;
      top: 0;
      z-index: 50;
      display: block;
    }
    header {
      display: flex;
      align-items: center;
      gap: 0.75rem;
      height: 60px;
      padding: 0 1.5rem;
      background: var(--panel);
      border-bottom: 1px solid var(--border);
    }
    .brand {
      display: flex;
      align-items: center;
      gap: 0.6rem;
      color: var(--text-strong);
      font-weight: 800;
      letter-spacing: -0.02em;
      text-decoration: none;
    }
    .mark {
      display: grid;
      place-items: center;
      width: 34px;
      height: 34px;
      border-radius: 10px;
      color: #fff;
      background: linear-gradient(135deg, #6366f1 0%, #06b6d4 100%);
    }
    .crumbs {
      flex: 1;
      min-width: 0;
      display: flex;
      align-items: center;
      gap: 0.4rem;
    }
    .ai-missing {
      display: inline-flex;
      align-items: center;
      gap: 0.4rem;
      padding: 0.32rem 0.65rem;
      border-radius: 999px;
      font-size: 0.78rem;
      font-weight: 600;
      text-decoration: none;
      color: var(--warn);
      background: var(--warn-bg);
    }
    @media (max-width: 700px) {
      header {
        padding: 0 0.9rem;
        gap: 0.5rem;
      }
      .name,
      .settings span,
      .ai-missing span {
        display: none;
      }
    }
  `,
})
export class Topbar {
  protected readonly t = inject(LanguageService).t;
  protected readonly theme = inject(ThemeService);
  private readonly status = inject(AppStatus);
  protected readonly dark = computed(() => this.theme.theme() === 'dark');
  protected readonly aiMissing = computed(() => this.status.health()?.llm_configured === false);

  constructor() {
    this.status.refresh();
  }
}
