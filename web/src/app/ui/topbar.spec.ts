import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { of, throwError } from 'rxjs';
import { HuntrApi } from '../api/huntr-api';
import { LanguageService } from '../core/language.service';
import { Topbar } from './topbar';

describe('Topbar', () => {
  async function render(api: object) {
    localStorage.clear();
    TestBed.configureTestingModule({ providers: [provideRouter([]), { provide: HuntrApi, useValue: { activeScans: () => of({ limit: 2, scans: [] }), ...api } }] });
    const fixture = TestBed.createComponent(Topbar);
    await fixture.whenStable();
    return { fixture, el: fixture.nativeElement as HTMLElement };
  }
  const health = (llm_configured: boolean) => ({ health: () => of({ llm_configured }) });

  it('shows the brand, and settings in the chosen language', async () => {
    const { fixture, el } = await render({ ...health(true), setLanguage: () => of({}) });
    expect(el.querySelector('.brand')?.textContent).toContain('HUNTR');
    const logo = el.querySelector<HTMLImageElement>('.brand img')!;
    expect([logo.getAttribute('src'), logo.alt]).toEqual(['huntr-logo.png', '']);
    expect(el.querySelector('a[href="/pengaturan"]')?.textContent).toContain('Pengaturan');
    expect(el.querySelector('app-active-scans-menu')?.textContent).toContain('Scan aktif');
    expect(el.textContent).not.toContain('AI belum diatur');
    TestBed.inject(LanguageService).use('en').subscribe();
    await fixture.whenStable();
    expect(el.querySelector('a[href="/pengaturan"]')?.textContent).toContain('Settings');
    localStorage.clear();
  });

  it('points to the AI settings while no AI is set up', async () => {
    const { el } = await render(health(false));
    expect(el.querySelector('a[href="/pengaturan?tab=ai"]')?.textContent).toContain('AI belum diatur');
  });

  it('does not claim the AI is missing when HUNTR cannot be reached', async () => {
    const { el } = await render({ health: () => throwError(() => new Error('mati')) });
    expect(el.textContent).not.toContain('AI belum diatur');
  });

  it('remembers the theme', async () => {
    const { fixture, el } = await render(health(true));
    el.querySelector<HTMLButtonElement>('.theme-btn')!.click();
    await fixture.whenStable();
    expect([document.documentElement.dataset['theme'], localStorage.getItem('haven_theme')]).toEqual(['light', 'light']);
    localStorage.clear();
  });
});
