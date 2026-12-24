import { Component, OnInit, inject, signal } from '@angular/core';
import { RouterLink, RouterLinkActive, RouterOutlet } from '@angular/router';
import { AptiScanApi, HealthResponse } from './api/aptiscan-api';
import { ToastService } from './core/toast.service';

@Component({
  selector: 'app-root',
  imports: [RouterOutlet, RouterLink, RouterLinkActive],
  templateUrl: './app.html',
  styleUrl: './app.css',
})
export class App implements OnInit {
  private readonly api = inject(AptiScanApi);
  protected readonly toastSvc = inject(ToastService);
  protected readonly health = signal<HealthResponse | null>(null);
  protected readonly theme = signal<'dark' | 'light'>('dark');

  ngOnInit(): void {
    const saved =
      typeof localStorage !== 'undefined' ? localStorage.getItem('aptiscan_theme') : null;
    const initial: 'dark' | 'light' = saved === 'light' ? 'light' : 'dark';
    this.applyTheme(initial);

    this.api.health().subscribe({
      next: (h) => this.health.set(h),
      error: () => this.health.set(null),
    });
  }

  protected toggleTheme(): void {
    const next = this.theme() === 'dark' ? 'light' : 'dark';
    this.applyTheme(next);
  }

  private applyTheme(mode: 'dark' | 'light'): void {
    this.theme.set(mode);
    if (typeof document !== 'undefined') {
      document.documentElement.dataset['theme'] = mode;
    }
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('aptiscan_theme', mode);
    }
  }
}
