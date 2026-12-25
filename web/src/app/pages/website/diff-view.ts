import { ChangeDetectionStrategy, Component, computed, inject, input, signal } from '@angular/core';
import { DiffLine, FindingPatchRecord } from '../../api/huntr-api';
import { foldUnchanged, toPairs } from '../../core/diff-pairs';
import { LanguageService } from '../../core/language.service';

interface SideRow {
  skipped?: number;
  line?: DiffLine | null;
  no?: number;
}

/** A fix in two columns: faulty code left in red, corrected code right in green. */
@Component({
  selector: 'app-diff-view',
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    @if (sides(); as columns) {
      <div class="scroll" tabindex="0">
        @for (side of columns; track side.kind) {
          <section class="side {{ side.kind }}" [attr.aria-label]="side.title" [style.--rows]="side.rows.length + 1">
            <header>{{ side.title }}</header>
            @for (row of side.rows; track $index) {
              @if (row.skipped) {
                <div class="skipped">{{ t().diff.skipped(row.skipped) }}</div>
              } @else if (row.line; as line) {
                <div class="line {{ line.kind }}">
                  <span class="no">{{ row.no }}</span>
                  <span class="mark">{{ line.kind === 'delete' ? '−' : line.kind === 'insert' ? '+' : '' }}</span>
                  <code>{{ line.text }}</code>
                </div>
              } @else {
                <div class="line filler" aria-hidden="true"></div>
              }
            }
          </section>
        }
      </div>
      @if (folded()) {
        <button type="button" class="ghost sm" (click)="whole.set(!whole())">{{ whole() ? t().diff.onlyChanges : t().diff.wholeFile }}</button>
      }
    } @else {
      <pre>{{ patch().unified_diff }}</pre>
    }
  `,
  styles: `
    /* Long lines wrap, so the change is always in view. Both sides share their rows and stay level. */
    .scroll {
      display: grid;
      grid-template-columns: repeat(2, minmax(0, 1fr));
      max-height: 500px;
      overflow: auto;
      border: 1px solid var(--border);
      border-radius: 11px;
      background: var(--panel);
    }
    .side {
      display: grid;
      grid-row: span var(--rows);
      grid-template-rows: subgrid;
    }
    .side.insert {
      border-left: 1px solid var(--border);
    }
    header {
      position: sticky;
      top: 0;
      padding: 0.5rem 0.8rem;
      font-size: 0.8rem;
      font-weight: 700;
    }
    .side.delete header {
      background: linear-gradient(var(--bad-bg), var(--bad-bg)) var(--panel);
      color: var(--bad);
    }
    .side.insert header {
      background: linear-gradient(var(--ok-bg), var(--ok-bg)) var(--panel);
      color: var(--ok);
    }
    .line,
    .skipped {
      display: flex;
      min-height: 1.6rem;
      font-family: ui-monospace, 'Cascadia Code', Consolas, monospace;
      font-size: 0.79rem;
      line-height: 1.6rem;
    }
    .line.delete {
      background: var(--diff-del-bg);
    }
    .line.insert {
      background: var(--diff-add-bg);
    }
    .line.filler {
      background: repeating-linear-gradient(-45deg, transparent 0 5px, rgba(148, 163, 184, 0.13) 5px 6px);
    }
    .no {
      flex: none;
      width: 3.3rem;
      padding-right: 0.6rem;
      color: var(--muted);
      text-align: right;
      user-select: none;
    }
    .mark {
      flex: none;
      width: 1.1rem;
      font-weight: 700;
      user-select: none;
    }
    .delete .mark {
      color: var(--bad);
    }
    .insert .mark {
      color: var(--ok);
    }
    .line code {
      flex: 1;
      min-width: 0;
      padding: 0 0.7rem 0 0;
      border: 0;
      background: none;
      color: var(--text);
      font: inherit;
      white-space: pre-wrap;
      overflow-wrap: anywhere;
    }
    .skipped {
      padding-left: 4.4rem;
      background: rgba(148, 163, 184, 0.09);
      color: var(--muted);
    }
    .ghost {
      margin-top: 0.4rem;
    }
    @media (max-width: 900px) {
      .scroll,
      .side {
        display: block;
      }
      .side.insert {
        border-left: 0;
      }
      .filler {
        display: none;
      }
    }
  `,
})
export class DiffView {
  readonly patch = input.required<FindingPatchRecord>();
  protected readonly t = inject(LanguageService).t;
  protected readonly whole = signal(false);

  private readonly pairs = computed(() => toPairs(this.patch().diff_lines ?? []));
  private readonly short = computed(() => foldUnchanged(this.pairs()));
  protected readonly folded = computed(() => this.short().some((r) => 'skipped' in r));

  protected readonly sides = computed(() => {
    if (!this.pairs().length) return null;
    const rows = this.whole() ? this.pairs() : this.short();
    const side = (key: 'left' | 'right'): SideRow[] =>
      rows.map((r) =>
        'skipped' in r ? r : { line: r[key], no: key === 'left' ? r.left?.old_line : r.right?.new_line },
      );
    return [
      { kind: 'delete', title: this.t().diff.faulty, rows: side('left') },
      { kind: 'insert', title: this.t().diff.fixed, rows: side('right') },
    ];
  });
}
