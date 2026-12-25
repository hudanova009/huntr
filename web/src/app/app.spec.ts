import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { of } from 'rxjs';
import { App } from './app';
import { HuntrApi } from './api/huntr-api';
import { ToastService } from './core/toast.service';

describe('App', () => {
  it('loads the language and shows notifications on every page', async () => {
    localStorage.clear();
    TestBed.configureTestingModule({
      providers: [provideRouter([]), { provide: HuntrApi, useValue: { getLanguage: () => of({ language: 'en' }) } }],
    });
    const fixture = TestBed.createComponent(App);
    TestBed.inject(ToastService).error('Gagal menyimpan');
    await fixture.whenStable();
    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('.toast-item')?.textContent).toContain('Gagal menyimpan');
    expect(el.querySelector('.toast-close')?.getAttribute('aria-label')).toBe('Close');
    localStorage.clear();
  });
});
