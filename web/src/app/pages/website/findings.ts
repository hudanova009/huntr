import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';
import { RouterLink } from '@angular/router';
import { FindingRecord, HuntrApi, Severity } from '../../api/huntr-api';
import { SET_ASIDE, SEVERITIES, findingStatusLabel, severityLabel } from '../../core/labels';
import { LanguageService } from '../../core/language.service';
import { perScan } from '../../core/per-scan';
import { isActive } from '../../core/scan-status';
import { WebsiteStore } from '../../core/website-store';
import { Empty } from '../../ui/empty';
import { Menu } from '../../ui/menu';
import { FindingCard } from './finding-card';

const functional = (f: FindingRecord) => f.finding_type === 'fungsional';
const rank = (f: FindingRecord) => {
  const i = SEVERITIES.indexOf(f.severity as Severity);
  return i < 0 ? SEVERITIES.length : i;
};

@Component({
  selector: 'app-findings',
  imports: [RouterLink, Menu, Empty, FindingCard],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    @if (store.scan(); as scan) {
      <header class="between head">
        <div>
          <h1>{{ t().pages.temuan }}</h1>
          <p class="muted">{{ t().findings.hint }}</p>
        </div>
        <app-menu icon="download" look="secondary" [label]="t().findings.report">
          @for (format of formats; track format.id) {
            <a [href]="api.reportUrl(scan.id, format.id)" download>{{ format.name }}</a>
          }
        </app-menu>
      </header>

      @if (data.failed()) {
        <app-empty kind="scan" [title]="t().common.notLoaded" [text]="t().errors.offline">
          <button type="button" (click)="data.refresh()">{{ t().common.retry }}</button>
        </app-empty>
      } @else if (!data.data()) {
        <div class="skeleton"></div>
        <div class="skeleton"></div>
      } @else if (!all().length) {
        @if (active()) {
          <app-empty kind="scan" [title]="t().findings.noneYet" [text]="t().findings.noneYetText" />
        } @else {
          <app-empty kind="clear" [title]="t().findings.none" [text]="t().findings.noneText" />
        }
      } @else {
        <div class="row filters">
          @if (hasFunctional()) {
            <div class="segmented" role="group" [attr.aria-label]="t().findings.filter">
              @for (k of kinds; track k) {
                <button type="button" [class.active]="kind() === k" [attr.aria-pressed]="kind() === k" (click)="kind.set(k)">{{ t().findings.kinds[k] }}</button>
              }
            </div>
          }
          @if (asideCount(); as n) {
            <button type="button" class="ghost sm" (click)="showAside.set(!showAside())">{{ showAside() ? t().findings.hideAside : t().findings.showAside(n) }}</button>
          }
        </div>
        @for (f of shown(); track f.id) {
          <app-finding-card [finding]="f" [codeSource]="store.website()!.code_source" [scan]="scan" [newer]="store.newer()" [compared]="comparison.data()?.labels?.[f.id] ?? null" [version]="version()" (changed)="reload()" />
        } @empty {
          <p class="muted">{{ t().findings.nothingHere }}</p>
        }
      }

      @if (data.data() && comparison.data(); as c) {
        @if (c.gone.length) {
          <section class="card gone">
            <h2>{{ t().findings.gone }} <span class="muted">{{ c.gone.length }}</span></h2>
            <p class="muted">{{ t().findings.goneText(c.base!.id) }}</p>
            <ul>
              @for (f of c.gone; track f.id) {
                <li>
                  <span class="pill {{ f.severity.toLowerCase() }}">{{ severity(t(), f.severity) }}</span>
                  <a [routerLink]="['/website', scan.website_id, 'scan', c.base!.id, 'temuan']">{{ f.name }}</a>
                  <span class="muted">#{{ f.id }} · {{ status(t(), f.status) }}</span>
                </li>
              }
            </ul>
          </section>
        }
      }
    }
  `,
  styles: `
    .head {
      margin-bottom: 1.3rem;
    }
    .head p {
      margin: 0;
    }
    .filters {
      margin-bottom: 1rem;
    }
    .filters:empty {
      display: none;
    }
    .gone {
      margin-top: 1.6rem;
    }
    .gone h2 {
      margin: 0;
      font-size: 1.05rem;
    }
    .gone p {
      margin: 0.35rem 0 0.9rem;
      font-size: 0.87rem;
    }
    .gone ul {
      margin: 0;
      padding: 0;
      list-style: none;
    }
    .gone li {
      display: flex;
      flex-wrap: wrap;
      gap: 0.35rem 0.7rem;
      align-items: center;
      padding: 0.55rem 0;
      border-top: 1px solid var(--border);
      font-size: 0.89rem;
      overflow-wrap: anywhere;
    }
    .skeleton {
      height: 220px;
      margin-bottom: 1.2rem;
      border-radius: 14px;
    }
  `,
})
export class Findings {
  protected readonly store = inject(WebsiteStore);
  protected readonly api = inject(HuntrApi);
  protected readonly t = inject(LanguageService).t;
  protected readonly formats = [
    { id: 'md', name: 'Markdown' },
    { id: 'csv', name: 'CSV' },
    { id: 'json', name: 'JSON' },
  ] as const;
  protected readonly kinds = ['semua', 'keamanan', 'fungsional'] as const;

  protected readonly data = perScan((id) => this.api.listFindings(id));
  protected readonly comparison = perScan((id) => this.api.getComparison(id));
  protected readonly severity = severityLabel;
  protected readonly status = findingStatusLabel;
  protected readonly active = computed(() => isActive(this.store.scan()!));
  protected readonly all = computed(() => this.data.data()?.findings ?? []);
  protected readonly hasFunctional = computed(() => this.all().some(functional));
  protected readonly kind = signal<'semua' | 'keamanan' | 'fungsional'>('semua');
  protected readonly showAside = signal(false);

  private readonly ofKind = computed(() =>
    this.all().filter((f) => !this.hasFunctional() || this.kind() === 'semua' || functional(f) === (this.kind() === 'fungsional')),
  );
  protected readonly asideCount = computed(() => this.ofKind().filter((f) => SET_ASIDE.includes(f.status)).length);
  protected readonly shown = computed(() =>
    this.ofKind()
      .filter((f) => this.showAside() || !SET_ASIDE.includes(f.status))
      .sort((a, b) => rank(a) - rank(b) || b.id - a.id),
  );

  protected readonly version = signal(0);

  protected reload(): void {
    this.version.update((n) => n + 1);
    this.data.refresh();
    this.store.refresh();
  }
}
