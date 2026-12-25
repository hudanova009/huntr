import { Injectable, computed, inject, signal } from '@angular/core';
import { Observable, catchError, map, throwError } from 'rxjs';
import { HuntrApi } from '../api/huntr-api';
import { en } from '../i18n/en';
import { Dict, id } from '../i18n/id';

export type Lang = 'id' | 'en';

export const DICTS: Record<Lang, Dict> = { id, en };

const KEY = 'haven_bahasa';

/** The language of the whole HUNTR. The server decides; the browser keeps a copy to start with. */
@Injectable({ providedIn: 'root' })
export class LanguageService {
  private readonly api = inject(HuntrApi);
  private readonly current = signal<Lang>('id');
  private choices = 0;

  readonly lang = this.current.asReadonly();
  readonly t = computed(() => DICTS[this.current()]);

  constructor() {
    this.show(localStorage.getItem(KEY) === 'en' ? 'en' : 'id');
  }

  load(): void {
    const before = this.choices;
    this.api.getLanguage().subscribe({
      next: ({ language }) => {
        if (before === this.choices) this.show(language);
      },
      error: () => undefined, // keep the copy
    });
  }

  use(lang: Lang): Observable<void> {
    const previous = this.current();
    this.choices++;
    this.show(lang);
    return this.api.setLanguage(lang).pipe(
      map(() => undefined),
      catchError((error) => {
        this.show(previous);
        return throwError(() => error);
      }),
    );
  }

  private show(lang: Lang): void {
    this.current.set(lang);
    localStorage.setItem(KEY, lang);
    document.documentElement.lang = lang;
    document.title = DICTS[lang].app.title;
  }
}
