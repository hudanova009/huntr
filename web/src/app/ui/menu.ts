import { ChangeDetectionStrategy, Component, ElementRef, inject, input, signal, viewChild } from '@angular/core';
import { Icon, IconName } from './icon';

/** A button that opens a list; put `<button>`s or links inside. */
@Component({
  selector: 'app-menu',
  imports: [Icon],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <button
      #trigger
      type="button"
      class="menu-trigger {{ look() }}"
      [attr.aria-label]="count() ? label() + ': ' + count() : label()"
      [attr.title]="iconOnly() ? label() : null"
      [attr.aria-expanded]="open()"
      aria-haspopup="true"
      (click)="open.set(!open())"
    >
      @if (icon(); as name) {
        <app-icon [name]="name" [size]="16" />
      }
      @if (!iconOnly()) {
        <span class="menu-label" [class.optional]="count()">{{ label() }}{{ count() ? ':' : '' }}</span>
        @if (count()) {
          &ngsp;<b>{{ count() }}</b>
        }
        <app-icon name="chevron-down" [size]="14" />
      }
    </button>
    @if (open()) {
      <div class="menu-list" (click)="open.set(false)"><ng-content /></div>
    }
  `,
  styles: `
    :host {
      position: relative;
      display: inline-flex;
      min-width: 0;
    }
    .menu-label {
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
    .menu-list {
      position: absolute;
      top: calc(100% + 6px);
      right: 0;
    }
    :host(.from-left) .menu-list {
      left: 0;
      right: auto;
    }
    :host(.across) .menu-list {
      width: 340px;
    }
    @media (max-width: 700px) {
      .menu-label.optional,
      .menu-label.optional ~ app-icon {
        display: none;
      }
      :host(.across) .menu-list {
        position: fixed;
        inset: 60px 1rem auto;
        width: auto;
        max-width: none;
      }
    }
  `,
  host: { '(document:click)': 'clicked($event)', '(document:keydown.escape)': 'escape()' },
})
export class Menu {
  readonly label = input.required<string>();
  /** Shown after the label, and alone where there is no room for both. */
  readonly count = input('');
  readonly icon = input<IconName>();
  readonly iconOnly = input(false);
  readonly look = input('secondary sm');

  protected readonly open = signal(false);
  private readonly trigger = viewChild.required<ElementRef<HTMLButtonElement>>('trigger');
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);

  protected clicked(event: MouseEvent): void {
    if (!event.composedPath().includes(this.host.nativeElement)) this.open.set(false);
  }

  protected escape(): void {
    if (!this.open()) return;
    this.open.set(false);
    this.trigger().nativeElement.focus();
  }
}
