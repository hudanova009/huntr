import { Injectable, signal } from '@angular/core';

export type ToastKind = 'error' | 'info' | 'success';

export interface Toast {
  id: number;
  kind: ToastKind;
  text: string;
}

/**
 * Lightweight app-wide toast host. Floating notifications that any page —
 * or the global HTTP error interceptor — can raise. Identical messages are
 * de-duplicated within a short window so repeated poll failures show once.
 */
@Injectable({ providedIn: 'root' })
export class ToastService {
  readonly toasts = signal<Toast[]>([]);
  private seq = 0;
  private readonly recent = new Map<string, number>();

  error(text: string): void {
    this.push('error', text, 8000);
  }

  info(text: string): void {
    this.push('info', text, 4000);
  }

  success(text: string): void {
    this.push('success', text, 4000);
  }

  dismiss(id: number): void {
    this.toasts.update((list) => list.filter((t) => t.id !== id));
  }

  private push(kind: ToastKind, text: string, ttl: number): void {
    const key = `${kind}:${text}`;
    const now = Date.now();
    const last = this.recent.get(key);
    if (last && now - last < 4000) return; // de-dupe bursts
    this.recent.set(key, now);

    const id = ++this.seq;
    this.toasts.update((list) => [...list, { id, kind, text }]);
    setTimeout(() => this.dismiss(id), ttl);
  }
}
