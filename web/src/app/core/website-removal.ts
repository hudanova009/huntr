import { Injectable, inject } from '@angular/core';
import { firstValueFrom } from 'rxjs';
import { HuntrApi, WebsiteSummary } from '../api/huntr-api';
import { ConfirmService } from '../ui/confirm';
import { ActiveScans } from './active-scans';
import { LanguageService } from './language.service';
import { isActive } from './scan-status';

/** Deletes a website, but first tells what goes with it. */
@Injectable({ providedIn: 'root' })
export class WebsiteRemoval {
  private readonly api = inject(HuntrApi);
  private readonly confirm = inject(ConfirmService);
  private readonly activeScans = inject(ActiveScans);
  private readonly t = inject(LanguageService).t;

  /** True once the website is gone. */
  async ask(site: WebsiteSummary): Promise<boolean> {
    const t = this.t().settings;
    const open = Object.values(site.open_findings).reduce((a, b) => a + b, 0);
    const lost = site.scan_count ? t.removeText(site.scan_count, open) : t.removeEmptyText;
    const yes = await this.confirm.ask({
      title: t.removeTitle(site.name),
      message: [lost, site.last_scan && isActive(site.last_scan) ? t.removeRunning : '', t.removeKeeps].filter(Boolean).join('\n\n'),
      confirmLabel: t.remove,
      danger: true,
    });
    if (!yes) return false;
    try {
      await firstValueFrom(this.api.deleteWebsite(site.id));
    } catch {
      return false; // the reason is already on screen
    }
    this.activeScans.refresh();
    return true;
  }
}
