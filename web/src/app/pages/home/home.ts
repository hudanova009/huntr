import { NgTemplateOutlet } from '@angular/common';
import { ChangeDetectionStrategy, Component, DestroyRef, inject, signal } from '@angular/core';
import { RouterLink } from '@angular/router';
import { HuntrApi, WebsiteSummary } from '../../api/huntr-api';
import { relativeTime } from '../../core/labels';
import { LanguageService } from '../../core/language.service';
import { isActive } from '../../core/scan-status';
import { WebsiteRemoval } from '../../core/website-removal';
import { Empty } from '../../ui/empty';
import { Icon, IconName } from '../../ui/icon';
import { ScanBadge } from '../../ui/scan-badge';
import { SeverityCounts } from '../../ui/severity-counts';
import { Topbar } from '../../ui/topbar';
import { AddWebsite } from './add-website';

const VIEWS = ['besar', 'kecil', 'detail'] as const;
type View = (typeof VIEWS)[number];

const VIEW_KEY = 'haven_tampilan_website';
const REFRESH_MS = 5000;

@Component({
  selector: 'app-home',
  imports: [NgTemplateOutlet, RouterLink, Topbar, Icon, Empty, ScanBadge, SeverityCounts, AddWebsite],
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: './home.html',
  styleUrl: './home.css',
})
export class Home {
  protected readonly api = inject(HuntrApi);
  private readonly language = inject(LanguageService);
  private readonly removal = inject(WebsiteRemoval);
  protected readonly t = this.language.t;

  protected readonly views = VIEWS;
  protected readonly viewIcons: Record<View, IconName> = { besar: 'tiles', kecil: 'rows', detail: 'list' };
  protected readonly view = signal<View>(
    VIEWS.find((v) => v === localStorage.getItem(VIEW_KEY)) ?? 'besar',
  );
  /** Null until the first answer. */
  protected readonly sites = signal<WebsiteSummary[] | null>(null);
  protected readonly offline = signal(false);
  protected readonly adding = signal(false);

  private timer?: ReturnType<typeof setTimeout>;
  private destroyed = false;

  constructor() {
    inject(DestroyRef).onDestroy(() => {
      this.destroyed = true;
      clearTimeout(this.timer);
    });
    this.load();
  }

  protected load(): void {
    clearTimeout(this.timer);
    this.api.listWebsites().subscribe({
      next: ({ websites }) => {
        this.sites.set(websites);
        this.offline.set(false);
        this.later();
      },
      error: () => {
        this.offline.set(true);
        this.later();
      },
    });
  }

  /** Ask again only while something can change by itself. */
  private later(): void {
    const changing = this.sites()?.some((w) => w.screenshot_pending || (w.last_scan && isActive(w.last_scan)));
    clearTimeout(this.timer);
    if (!this.destroyed && (changing || (this.offline() && this.sites()))) {
      this.timer = setTimeout(() => this.load(), REFRESH_MS);
    }
  }

  protected show(view: View): void {
    this.view.set(view);
    localStorage.setItem(VIEW_KEY, view);
  }

  protected capture(site: WebsiteSummary): void {
    this.api.captureScreenshot(site.id).subscribe({ next: () => this.load(), error: () => undefined });
  }

  protected async remove(site: WebsiteSummary): Promise<void> {
    if (await this.removal.ask(site)) this.load();
  }

  /** "127.0.0.1:3000" for "http://127.0.0.1:3000/". */
  protected address(site: WebsiteSummary): string {
    return site.url.replace(/^https?:\/\//, '').replace(/\/$/, '') || this.t().home.noAddress;
  }

  /** Still moving or stopped halfway: the percentage says more than the findings. */
  protected unfinished(site: WebsiteSummary): boolean {
    return !!site.last_scan && (isActive(site.last_scan) || site.last_scan.status !== 'achieved');
  }

  protected openCount(site: WebsiteSummary): number {
    return Object.values(site.open_findings).reduce((a, b) => a + b, 0);
  }

  protected ago(iso: string): string {
    return relativeTime(this.language.lang(), iso);
  }
}
