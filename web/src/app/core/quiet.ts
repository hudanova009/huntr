import { HttpContext, HttpContextToken } from '@angular/common/http';

/** Set on requests whose failure the page shows by itself, so no notification appears. */
export const QUIET = new HttpContextToken<boolean>(() => false);

export const quietly = () => ({ context: new HttpContext().set(QUIET, true) });
