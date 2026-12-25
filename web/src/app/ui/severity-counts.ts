import { ChangeDetectionStrategy, Component, computed, inject, input } from '@angular/core';
import { Severity } from '../api/haven-api';
import { LanguageService } from '../core/language.service';
import { SEVERITIES, severityLabel } from '../core/labels';

/** "1 Tinggi  3 Rendah": only the severities that occur. */
@Component({
  selector: 'app-severity-counts',
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `@for (s of shown(); track s.name) {
    <span class="pill {{ s.name.toLowerCase() }}">{{ s.count }} {{ s.label }}</span>
  }`,
  styles: `
    :host {
      display: inline-flex;
      flex-wrap: wrap;
      gap: 0.35rem;
    }
  `,
})
export class SeverityCounts {
  readonly counts = input.required<Record<Severity, number>>();
  private readonly t = inject(LanguageService).t;
  protected readonly shown = computed(() =>
    SEVERITIES.map((name) => ({ name, count: this.counts()[name] ?? 0, label: severityLabel(this.t(), name) })).filter(
      (s) => s.count > 0,
    ),
  );
}
