import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { LanguageService } from './language.service';

describe('LanguageService', () => {
  let http: HttpTestingController;

  beforeEach(() => {
    localStorage.clear();
    TestBed.configureTestingModule({ providers: [provideHttpClient(), provideHttpClientTesting()] });
    http = TestBed.inject(HttpTestingController);
  });
  afterEach(() => localStorage.clear());

  it('starts in Indonesian and follows the server', () => {
    localStorage.setItem('haven_bahasa', 'id');
    const language = TestBed.inject(LanguageService);
    expect(language.t().common.cancel).toBe('Batal');
    language.load();
    http.expectOne('/api/language').flush({ language: 'en' });
    expect(language.lang()).toBe('en');
    expect(language.t().common.cancel).toBe('Cancel');
    expect(document.documentElement.lang).toBe('en');
    expect(document.title).toContain('Website Security');
    expect(localStorage.getItem('haven_bahasa')).toBe('en');
  });

  it('saves the choice on the server', () => {
    const language = TestBed.inject(LanguageService);
    language.use('en').subscribe();
    const request = http.expectOne('/api/language');
    expect([request.request.method, request.request.body]).toEqual(['PUT', { language: 'en' }]);
    request.flush({ language: 'en' });
    expect(language.lang()).toBe('en');
  });

  it('goes back when the server refuses', () => {
    const language = TestBed.inject(LanguageService);
    let failed = false;
    language.use('en').subscribe({ error: () => (failed = true) });
    http.expectOne('/api/language').flush({}, { status: 500, statusText: 'x' });
    expect([failed, language.lang(), document.documentElement.lang]).toEqual([true, 'id', 'id']);
  });

  it('ignores an old answer that arrives after a new choice', () => {
    const language = TestBed.inject(LanguageService);
    language.load();
    const slow = http.expectOne('/api/language');
    language.use('en').subscribe();
    http.expectOne((r) => r.method === 'PUT').flush({ language: 'en' });
    slow.flush({ language: 'id' });
    expect(language.lang()).toBe('en');
  });
});
