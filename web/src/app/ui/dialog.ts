import {
  ChangeDetectionStrategy,
  Component,
  ElementRef,
  afterNextRender,
  inject,
  input,
  output,
  viewChild,
} from '@angular/core';
import { LanguageService } from '../core/language.service';
import { Icon } from './icon';

/** Open for as long as it exists: put it inside `@if` and remove it on `closed`. */
@Component({
  selector: 'app-dialog',
  imports: [Icon],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <dialog #dialog [class.wide]="wide()" [attr.aria-label]="title()" (cancel)="cancel($event)">
      <header class="between">
        <h2>{{ title() }}</h2>
        <button type="button" class="ghost icon" [attr.aria-label]="t().common.close" (click)="closed.emit()">
          <app-icon name="x" />
        </button>
      </header>
      <ng-content />
    </dialog>
  `,
  styles: `
    dialog {
      width: min(460px, calc(100vw - 2rem));
      max-height: calc(100vh - 2rem);
      overflow: auto;
      padding: 1.35rem 1.5rem 1.5rem;
      border: 1px solid var(--border);
      border-radius: 16px;
      background: var(--panel);
      color: var(--text);
      box-shadow: 0 24px 60px rgba(2, 6, 23, 0.45);
    }
    dialog.wide {
      width: min(720px, calc(100vw - 2rem));
    }
    dialog::backdrop {
      background: rgba(2, 6, 23, 0.6);
    }
    header {
      margin-bottom: 0.9rem;
      flex-wrap: nowrap;
    }
    h2 {
      margin: 0;
      font-size: 1.15rem;
    }
  `,
})
export class Dialog {
  readonly title = input.required<string>();
  readonly wide = input(false);
  readonly closed = output<void>();

  protected readonly t = inject(LanguageService).t;
  private readonly dialog = viewChild.required<ElementRef<HTMLDialogElement>>('dialog');

  constructor() {
    afterNextRender(() => {
      const el = this.dialog().nativeElement;
      if (el.showModal) el.showModal();
      else el.setAttribute('open', '');
    });
  }

  /** Escape: the owner decides, so the dialog must not close by itself. */
  protected cancel(event: Event): void {
    if (event.target !== this.dialog().nativeElement) return; // a file picker inside also sends it
    event.preventDefault();
    this.closed.emit();
  }
}
