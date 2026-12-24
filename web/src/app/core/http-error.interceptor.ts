import { HttpErrorResponse, HttpInterceptorFn } from '@angular/common/http';
import { inject } from '@angular/core';
import { catchError, throwError } from 'rxjs';
import { ToastService } from './toast.service';

/** Best human-readable message from a failed response body. */
function extractMessage(err: HttpErrorResponse): string {
  const body = err.error;
  if (typeof body === 'string' && body.trim()) return body.trim();
  if (body && typeof body === 'object') {
    // App format: { error: "..." }  OR upstream: { error: { message: "..." } }
    const e = (body as Record<string, unknown>)['error'];
    if (typeof e === 'string' && e.trim()) return e.trim();
    if (e && typeof e === 'object') {
      const m = (e as Record<string, unknown>)['message'];
      if (typeof m === 'string' && m.trim()) return m.trim();
    }
    const m = (body as Record<string, unknown>)['message'];
    if (typeof m === 'string' && m.trim()) return m.trim();
  }
  return err.statusText || 'Terjadi kesalahan';
}

/**
 * Surfaces every failed HTTP request as a floating error toast so failures
 * (401, 500, …) are never silent on any page. Re-throws so callers can still
 * handle the error themselves.
 */
export const httpErrorInterceptor: HttpInterceptorFn = (req, next) => {
  const toast = inject(ToastService);
  return next(req).pipe(
    catchError((err: HttpErrorResponse) => {
      if (err.status === 0) {
        toast.error('Tidak dapat terhubung ke server AptiScan.');
      } else {
        toast.error(`HTTP ${err.status}: ${extractMessage(err)}`);
      }
      return throwError(() => err);
    }),
  );
};
