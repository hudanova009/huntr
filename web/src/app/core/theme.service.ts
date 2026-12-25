import { Injectable, signal } from '@angular/core';

export type Theme = 'dark' | 'light';

const KEY = 'haven_theme';

@Injectable({ providedIn: 'root' })
export class ThemeService {
  private readonly current = signal<Theme>('dark');
  readonly theme = this.current.asReadonly();

  constructor() {
    this.show(localStorage.getItem(KEY) === 'light' ? 'light' : 'dark');
  }

  toggle(): void {
    this.show(this.current() === 'dark' ? 'light' : 'dark');
    localStorage.setItem(KEY, this.current());
  }

  private show(theme: Theme): void {
    this.current.set(theme);
    document.documentElement.dataset['theme'] = theme;
  }
}
