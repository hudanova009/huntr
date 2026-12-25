import { ChangeDetectionStrategy, Component, Injectable, inject, signal } from '@angular/core';
import { LanguageService } from '../core/language.service';
import { Dialog } from './dialog';

export interface Question {
  title: string;
  message: string;
  confirmLabel: string;
  danger?: boolean;
}

@Injectable({ providedIn: 'root' })
export class ConfirmService {
  readonly question = signal<Question | null>(null);
  private resolve: (yes: boolean) => void = () => undefined;

  /** True only when the confirm button is pressed. */
  ask(question: Question): Promise<boolean> {
    this.resolve(false);
    this.question.set(question);
    return new Promise((resolve) => (this.resolve = resolve));
  }

  answer(yes: boolean): void {
    this.question.set(null);
    this.resolve(yes);
  }
}

@Component({
  selector: 'app-confirm-host',
  imports: [Dialog],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    @if (confirm.question(); as q) {
      <app-dialog [title]="q.title" (closed)="confirm.answer(false)">
        <p>{{ q.message }}</p>
        <div class="row end">
          <button type="button" class="secondary" (click)="confirm.answer(false)">{{ t().common.cancel }}</button>
          <button type="button" [class.danger]="q.danger" (click)="confirm.answer(true)">{{ q.confirmLabel }}</button>
        </div>
      </app-dialog>
    }
  `,
  styles: `
    p {
      margin: 0 0 1.25rem;
      line-height: 1.55;
      white-space: pre-line;
    }
  `,
})
export class ConfirmHost {
  protected readonly confirm = inject(ConfirmService);
  protected readonly t = inject(LanguageService).t;
}
