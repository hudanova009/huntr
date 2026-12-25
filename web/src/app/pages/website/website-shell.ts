import { ChangeDetectionStrategy, Component, computed, effect, inject, untracked } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, NavigationEnd, Router, RouterLink, RouterLinkActive, RouterOutlet } from '@angular/router';
import { filter, map, startWith } from 'rxjs';
import { TaskRecord } from '../../api/haven-api';
import { relativeTime } from '../../core/labels';
import { LanguageService } from '../../core/language.service';
import { ScanPage, landingPage } from '../../core/scan-status';
import { WebsiteStore } from '../../core/website-store';
import { Empty } from '../../ui/empty';
import { Icon, IconName } from '../../ui/icon';
import { Menu } from '../../ui/menu';
import { ScanBadge } from '../../ui/scan-badge';
import { Topbar } from '../../ui/topbar';
import { StartScan } from './start-scan';

const SCAN_PAGES: { page: ScanPage; icon: IconName }[] = [
  { page: 'ringkasan', icon: 'home' },
  { page: 'progres', icon: 'activity' },
  { page: 'temuan', icon: 'shield' },
  { page: 'browser', icon: 'browser' },
  { page: 'lalu-lintas', icon: 'traffic' },
  { page: 'persetujuan', icon: 'hand' },
];

/** Frame of every page of one website: breadcrumb, sidebar and the page itself. */
@Component({
  selector: 'app-website-shell',
  imports: [RouterOutlet, RouterLink, RouterLinkActive, Topbar, Menu, Icon, ScanBadge, Empty, StartScan],
  providers: [WebsiteStore],
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: './website-shell.html',
  styleUrl: './website-shell.css',
})
export class WebsiteShell {
  protected readonly store = inject(WebsiteStore);
  private readonly language = inject(LanguageService);
  protected readonly t = this.language.t;
  private readonly router = inject(Router);
  protected readonly pages = SCAN_PAGES;

  private readonly websiteId = toSignal(inject(ActivatedRoute).paramMap.pipe(map((p) => Number(p.get('wid')))), {
    requireSync: true,
  });
  /** The scan page now open, null on pages about the website itself. */
  private readonly page = toSignal(
    this.router.events.pipe(
      filter((e) => e instanceof NavigationEnd),
      startWith(null),
      map(() => (/\/scan\/\d+\/([a-z-]+)/.exec(this.router.url)?.[1] as ScanPage) ?? null),
    ),
    { requireSync: true },
  );

  protected readonly badges = computed<Partial<Record<ScanPage, number>>>(() => ({
    temuan: this.store.scan()?.progress?.findings_count,
    persetujuan: this.store.scan()?.pending_approvals,
  }));

  constructor() {
    effect(() => {
      const id = this.websiteId();
      untracked(() => this.store.open(id));
    });
  }

  protected choose(scan: TaskRecord): void {
    this.router.navigate(['/website', this.websiteId(), 'scan', scan.id, this.page() ?? landingPage(scan)]);
  }

  protected ago(iso: string): string {
    return relativeTime(this.language.lang(), iso);
  }
}
