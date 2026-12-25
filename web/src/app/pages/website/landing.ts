import { ChangeDetectionStrategy, Component, effect, inject } from '@angular/core';
import { Router, RouterLink } from '@angular/router';
import { LanguageService } from '../../core/language.service';
import { landingPage } from '../../core/scan-status';
import { WebsiteStore } from '../../core/website-store';
import { Empty } from '../../ui/empty';
import { Icon } from '../../ui/icon';

/** `/website/3`: goes on to the newest scan, or invites to start the first one. */
@Component({
  selector: 'app-landing',
  imports: [RouterLink, Empty, Icon],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    @if (!store.scans().length) {
      <app-empty kind="scan" [title]="t().site.noScanTitle" [text]="store.website()?.url ? t().site.noScanText : t().site.noAddressText">
        @if (store.website()?.url) {
          <button type="button" (click)="store.starting.set(true)"><app-icon name="play" [size]="16" /> {{ t().scan.start }}</button>
        } @else {
          <a class="btn" [routerLink]="['/website', store.website()?.id, 'atur']">{{ t().site.enterAddress }}</a>
        }
      </app-empty>
    }
  `,
})
export class Landing {
  protected readonly store = inject(WebsiteStore);
  protected readonly t = inject(LanguageService).t;

  constructor() {
    const router = inject(Router);
    effect(() => {
      const site = this.store.website();
      const newest = this.store.scans()[0];
      if (site && newest) {
        router.navigate(['/website', site.id, 'scan', newest.id, landingPage(newest)], { replaceUrl: true });
      }
    });
  }
}
