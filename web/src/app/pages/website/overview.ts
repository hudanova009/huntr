import { ChangeDetectionStrategy, Component, computed, inject } from '@angular/core';
import { RouterLink } from '@angular/router';
import { HavenApi, Severity } from '../../api/haven-api';
import { scanTypeName } from '../../core/goal-templates';
import { SET_ASIDE, relativeTime } from '../../core/labels';
import { LanguageService } from '../../core/language.service';
import { perScan } from '../../core/per-scan';
import { endReason, landingPage } from '../../core/scan-status';
import { WebsiteStore } from '../../core/website-store';
import { Icon } from '../../ui/icon';
import { ScanBadge } from '../../ui/scan-badge';
import { SeverityCounts } from '../../ui/severity-counts';

@Component({
  selector: 'app-overview',
  imports: [RouterLink, Icon, ScanBadge, SeverityCounts],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    @if (store.scan(); as scan) {
      <header class="between head">
        <div>
          <h1>{{ t().pages.ringkasan }}</h1>
          <p class="muted">{{ scan.title }}</p>
        </div>
        <button type="button" class="secondary" [disabled]="store.busy() || !store.website()?.url" [title]="store.busy() ? t().scan.waitForOther : ''" (click)="store.starting.set(true)">
          <app-icon name="refresh" [size]="16" /> {{ t().scan.again }}
        </button>
      </header>

      <div class="columns">
        <section class="card">
          <h2>{{ t().overview.result }}</h2>
          @if (counts(); as c) {
            <div class="big">{{ total() }}</div>
            <p class="muted">{{ t().overview.openFindings }}</p>
            <app-severity-counts [counts]="c" />
            @if (changes(); as text) {
              <p class="changes">{{ text }}</p>
            }
            <a class="btn" [routerLink]="['/website', scan.website_id, 'scan', scan.id, page()]">{{ page() === 'temuan' ? t().overview.seeFindings : t().overview.seeProgress }}</a>
          } @else if (findings.failed()) {
            <p class="muted">{{ t().common.notLoaded }}</p>
          } @else {
            <div class="skeleton"></div>
          }
        </section>

        <section class="card">
          <h2>{{ t().overview.about }}</h2>
          <dl>
            <dt>{{ t().overview.status }}</dt>
            <dd><app-scan-badge [scan]="scan" /> @if (scan.status !== 'achieved') { <span>{{ scan.progress?.percent ?? 0 }}%</span> }</dd>
            @if (ended(); as why) {
              <dt>{{ t().overview.ended }}</dt>
              <dd>{{ why }}</dd>
            }
            <dt>{{ t().overview.started }}</dt>
            <dd>{{ ago(scan.created_at) }}</dd>
            <dt>{{ t().overview.type }}</dt>
            <dd>{{ typeName(scan.scan_type) }}</dd>
            <dt>{{ t().overview.code }}</dt>
            <dd>
              @if (store.website()!.code_source.configured) {
                {{ t().home.code[store.website()!.code_source.kind] }} <code>{{ store.website()!.code_source.root }}</code>
              } @else {
                <a [routerLink]="['/website', scan.website_id, 'atur']">{{ t().overview.setCode }}</a>
              }
            </dd>
            <dt>{{ t().overview.goal }}</dt>
            <dd class="goal">{{ scan.goal }}</dd>
          </dl>
        </section>
      </div>
    }
  `,
  styles: `
    .head {
      margin-bottom: 1.3rem;
    }
    .head p {
      margin: 0;
    }
    .columns {
      display: grid;
      grid-template-columns: minmax(240px, 1fr) minmax(0, 2fr);
      gap: 1.1rem;
      align-items: start;
    }
    .big {
      color: var(--text-strong);
      font-size: 3rem;
      font-weight: 800;
      letter-spacing: -0.04em;
      line-height: 1;
    }
    .card p {
      margin: 0.35rem 0 0.9rem;
    }
    .card .changes {
      margin: 0.9rem 0 0;
      font-size: 0.87rem;
    }
    .card .btn {
      margin-top: 1.1rem;
      width: 100%;
    }
    .skeleton {
      height: 130px;
      border-radius: 10px;
    }
    dl {
      display: grid;
      grid-template-columns: max-content minmax(0, 1fr);
      gap: 0.75rem 1.4rem;
      margin: 0;
      font-size: 0.89rem;
    }
    dt {
      color: var(--muted);
    }
    dd {
      margin: 0;
      overflow-wrap: anywhere;
    }
    .goal {
      line-height: 1.55;
    }
    @media (max-width: 1000px) {
      .columns {
        grid-template-columns: minmax(0, 1fr);
      }
    }
  `,
})
export class Overview {
  protected readonly store = inject(WebsiteStore);
  private readonly language = inject(LanguageService);
  protected readonly t = this.language.t;
  private readonly api = inject(HavenApi);

  protected readonly findings = perScan((id) => this.api.listFindings(id));
  protected readonly counts = computed(() => {
    const data = this.findings.data();
    if (!data) return null;
    const counts: Record<Severity, number> = { Critical: 0, High: 0, Medium: 0, Low: 0, Info: 0 };
    for (const f of data.findings) {
      if (['open', 'confirmed'].includes(f.status) && f.severity in counts) counts[f.severity as Severity]++;
    }
    return counts;
  });
  private readonly comparison = perScan((id) => this.api.getComparison(id));
  /** What changed since the scan before, in one line. */
  protected readonly changes = computed(() => {
    const c = this.comparison.data();
    const data = this.findings.data();
    if (!c?.base || !data) return '';
    const count = (label: string) => data.findings.filter((f) => c.labels[f.id] === label && !SET_ASIDE.includes(f.status)).length;
    return this.t().overview.compared(count('new'), count('still'), c.finished ? c.gone.length : null, c.base.id);
  });
  protected readonly total = computed(() => Object.values(this.counts() ?? {}).reduce((a, b) => a + b, 0));
  protected readonly ended = computed(() => endReason(this.t(), this.store.scan()!));
  protected readonly page = computed(() => landingPage(this.store.scan()!));

  protected typeName(type: string): string {
    return scanTypeName(this.t(), type);
  }

  protected ago(iso: string): string {
    return relativeTime(this.language.lang(), iso);
  }
}
