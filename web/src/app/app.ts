import { ChangeDetectionStrategy, Component, inject } from '@angular/core';
import { RouterOutlet } from '@angular/router';
import { LanguageService } from './core/language.service';
import { ThemeService } from './core/theme.service';
import { ToastService } from './core/toast.service';
import { ConfirmHost } from './ui/confirm';
import { Icon } from './ui/icon';

@Component({
  selector: 'app-root',
  imports: [RouterOutlet, ConfirmHost, Icon],
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: './app.html',
})
export class App {
  protected readonly toastSvc = inject(ToastService);
  private readonly language = inject(LanguageService);
  protected readonly t = this.language.t;

  constructor() {
    inject(ThemeService); // applies the saved theme before the first page
    this.language.load();
  }
}
