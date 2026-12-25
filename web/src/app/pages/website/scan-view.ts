import { ChangeDetectionStrategy, Component, effect, inject, untracked } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, RouterLink, RouterOutlet } from '@angular/router';
import { map } from 'rxjs';
import { LanguageService } from '../../core/language.service';
import { WebsiteStore } from '../../core/website-store';
import { Empty } from '../../ui/empty';

/** `/website/3/scan/5/…`: its pages exist only while the scan belongs to the website. */
@Component({
  selector: 'app-scan-view',
  imports: [RouterOutlet, RouterLink, Empty],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    @if (store.scan()) {
      <router-outlet />
    } @else if (!store.loading()) {
      <app-empty kind="scan" [title]="t().site.wrongScanTitle" [text]="t().site.wrongScanText">
        <a class="btn" [routerLink]="['/website', store.website()?.id, 'riwayat']">{{ t().pages.riwayat }}</a>
      </app-empty>
    }
  `,
})
export class ScanView {
  protected readonly store = inject(WebsiteStore);
  protected readonly t = inject(LanguageService).t;

  constructor() {
    const id = toSignal(inject(ActivatedRoute).paramMap.pipe(map((p) => Number(p.get('sid')))), { requireSync: true });
    this.store.selectScan(id());
    effect(() => {
      const scan = id();
      untracked(() => this.store.selectScan(scan));
    });
  }
}
