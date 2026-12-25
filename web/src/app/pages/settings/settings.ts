import { ChangeDetectionStrategy, Component, computed, inject } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, RouterLink } from '@angular/router';
import { LanguageService } from '../../core/language.service';
import { Icon, IconName } from '../../ui/icon';
import { Topbar } from '../../ui/topbar';
import { AiServices } from './ai-services';
import { ApprovalRules } from './approval-rules';
import { HttpLab } from './http-lab';
import { LanguageChoice } from './language-choice';
import { Playbooks } from './playbooks';
import { ScanLimit } from './scan-limit';
import { Speed } from './speed';

type Tab = 'ai' | 'bahasa' | 'kecepatan' | 'aturan' | 'panduan' | 'lab';

/** Settings of HUNTR itself; what belongs to one website is set on that website. */
@Component({
  selector: 'app-settings',
  imports: [RouterLink, Topbar, Icon, AiServices, LanguageChoice, Speed, ScanLimit, ApprovalRules, Playbooks, HttpLab],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <app-topbar>
      <app-icon class="sep" name="chevron-right" [size]="15" />
      <a class="crumb" routerLink="/">{{ t().topbar.home }}</a>
      <app-icon class="sep" name="chevron-right" [size]="15" />
      <span class="crumb here">{{ t().topbar.settings }}</span>
    </app-topbar>
    <div class="layout">
      <nav [attr.aria-label]="t().topbar.settings">
        @for (item of tabs; track item.tab) {
          <a routerLink="/pengaturan" [queryParams]="{ tab: item.tab }" [class.active]="tab() === item.tab" [attr.aria-current]="tab() === item.tab ? 'page' : null">
            <app-icon [name]="item.icon" /> <span>{{ t().config.tabs[item.tab] }}</span>
          </a>
        }
      </nav>
      <main>
        <h1>{{ t().config.tabs[tab()] }}</h1>
        <p class="muted">{{ t().config.hints[tab()] }}</p>
        @switch (tab()) {
          @case ('ai') {
            <app-ai-services />
          }
          @case ('bahasa') {
            <app-language-choice />
          }
          @case ('kecepatan') {
            <app-speed />
            <app-scan-limit />
          }
          @case ('aturan') {
            <app-approval-rules />
          }
          @case ('panduan') {
            <app-playbooks />
          }
          @case ('lab') {
            <app-http-lab />
          }
        }
      </main>
    </div>
  `,
  styles: `
    .sep {
      color: var(--muted);
      opacity: 0.7;
    }
    .crumb {
      color: var(--muted);
      font-size: 0.88rem;
      font-weight: 600;
      text-decoration: none;
      white-space: nowrap;
    }
    a.crumb:hover,
    .crumb.here {
      color: var(--text-strong);
    }
    .layout {
      display: grid;
      grid-template-columns: 224px minmax(0, 1fr);
      max-width: 1300px;
      margin: 0 auto;
    }
    nav {
      position: sticky;
      top: 60px;
      align-self: start;
      display: flex;
      flex-direction: column;
      gap: 0.2rem;
      padding: 1.5rem 0.75rem;
    }
    nav a {
      display: flex;
      align-items: center;
      gap: 0.65rem;
      padding: 0.58rem 0.75rem;
      border-radius: 10px;
      color: var(--muted);
      font-size: 0.89rem;
      font-weight: 600;
      text-decoration: none;
      white-space: nowrap;
    }
    nav a:hover {
      background: rgba(99, 102, 241, 0.08);
      color: var(--text-strong);
    }
    nav a.active {
      background: rgba(99, 102, 241, 0.15);
      color: var(--link);
    }
    main {
      min-width: 0;
      padding: 1.9rem 1.5rem 3.5rem;
    }
    main > p {
      max-width: 70ch;
      margin: 0 0 1.4rem;
      line-height: 1.55;
    }
    @media (max-width: 800px) {
      .sep:first-child,
      a.crumb {
        display: none;
      }
      .layout {
        grid-template-columns: minmax(0, 1fr);
      }
      nav {
        position: static;
        flex-direction: row;
        overflow-x: auto;
        padding: 0.75rem 0.9rem 0;
      }
      main {
        padding: 1.2rem 0.9rem 3rem;
      }
    }
  `,
})
export class Settings {
  protected readonly t = inject(LanguageService).t;
  protected readonly tabs: { tab: Tab; icon: IconName }[] = [
    { tab: 'ai', icon: 'sparkles' },
    { tab: 'bahasa', icon: 'language' },
    { tab: 'kecepatan', icon: 'activity' },
    { tab: 'aturan', icon: 'hand' },
    { tab: 'panduan', icon: 'list' },
    { tab: 'lab', icon: 'code' },
  ];
  private readonly query = toSignal(inject(ActivatedRoute).queryParamMap);
  protected readonly tab = computed<Tab>(() => {
    const asked = this.query()?.get('tab');
    return this.tabs.find((item) => item.tab === asked)?.tab ?? 'ai';
  });
}
