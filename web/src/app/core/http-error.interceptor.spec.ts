import { HttpClient, HttpContext, provideHttpClient, withInterceptors } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { httpErrorInterceptor } from './http-error.interceptor';
import { QUIET } from './quiet';
import { ToastService } from './toast.service';

describe('httpErrorInterceptor', () => {
  function fail(context: HttpContext, body: unknown, status = 409): string[] {
    TestBed.configureTestingModule({
      providers: [provideHttpClient(withInterceptors([httpErrorInterceptor])), provideHttpClientTesting()],
    });
    TestBed.inject(HttpClient).get('/x', { context }).subscribe({ error: () => undefined });
    const request = TestBed.inject(HttpTestingController).expectOne('/x');
    if (status === 0) request.error(new ProgressEvent('error'));
    else request.flush(body as object, { status, statusText: 'x' });
    return TestBed.inject(ToastService).toasts().map((t) => t.text);
  }

  it('shows what the server said', () => {
    expect(fail(new HttpContext(), { error: 'Alamat sudah terdaftar.' })).toEqual(['Alamat sudah terdaftar.']);
  });

  it('explains a server that cannot be reached', () => {
    expect(fail(new HttpContext(), null, 0)).toEqual(['HUNTR tidak bisa dihubungi. Pastikan masih berjalan.']);
  });

  it('stays silent when the page shows the error itself', () => {
    expect(fail(new HttpContext().set(QUIET, true), { error: 'x' })).toEqual([]);
  });
});
