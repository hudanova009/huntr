import { HttpErrorResponse, HttpInterceptorFn } from '@angular/common/http';
import { Injector, inject } from '@angular/core';
import { catchError, throwError } from 'rxjs';
import { Dict } from '../i18n/id';
import { LanguageService } from './language.service';
import { QUIET } from './quiet';
import { ToastService } from './toast.service';

/** What went wrong, in the server's words when it gave any. */
export function errorText(t: Dict, err: unknown): string {
  if (!(err instanceof HttpErrorResponse)) return String((err as Error)?.message ?? err);
  if (err.status === 0) return t.errors.offline;
  const said = err.error?.error?.message ?? err.error?.error ?? err.error?.message;
  return typeof said === 'string' && said.trim() ? said.trim() : t.errors.unknown(err.status);
}

/** Shows every failed request as a notification, unless the request is QUIET. */
export const httpErrorInterceptor: HttpInterceptorFn = (req, next) => {
  const toast = inject(ToastService);
  const injector = inject(Injector); // the language service itself sends requests
  return next(req).pipe(
    catchError((err: HttpErrorResponse) => {
      if (!req.context.get(QUIET)) toast.error(errorText(injector.get(LanguageService).t(), err));
      return throwError(() => err);
    }),
  );
};
