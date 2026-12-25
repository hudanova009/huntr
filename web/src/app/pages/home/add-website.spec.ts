import { HttpErrorResponse } from '@angular/common/http';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { Observable, Subject, of, throwError } from 'rxjs';
import { HuntrApi } from '../../api/huntr-api';
import { AddWebsite } from './add-website';

describe('AddWebsite', () => {
  function render(answer: Observable<unknown> = of({ website: { id: 5 } })) {
    const createWebsite = vi.fn((_: object) => answer);
    TestBed.configureTestingModule({
      providers: [provideRouter([]), { provide: HuntrApi, useValue: { createWebsite } }],
    });
    const fixture = TestBed.createComponent(AddWebsite);
    const saved = vi.fn();
    fixture.componentInstance.saved.subscribe(saved);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const field = (name: string) => el.querySelector<HTMLInputElement>(`[name=${name}]`)!;
    const type = (name: string, value: string) => {
      field(name).value = value;
      field(name).dispatchEvent(new Event('input'));
      fixture.detectChanges();
    };
    const press = (text: string) => {
      [...el.querySelectorAll('button')].find((b) => b.textContent!.trim().startsWith(text))!.click();
      fixture.detectChanges();
    };
    return { fixture, el, field, type, press, createWebsite, saved };
  }
  const refusal = (status: number, error: object) => throwError(() => new HttpErrorResponse({ status, error }));

  it('saves the website with everything filled in', () => {
    const { type, press, createWebsite, saved } = render();
    type('name', 'SP-Lapor');
    type('url', ' http://127.0.0.1:3000 ');
    type('extra', 'http://api.lapor.id\n\n http://cdn.lapor.id ');
    press('Folder lokal');
    type('folder', 'D:/lapor');
    press('Tambah akun uji');
    type('role', 'Admin');
    type('username', 'admin');
    press('Tambah akun uji'); // stays empty, so it is not sent
    press('Simpan');
    expect(createWebsite.mock.calls).toEqual([
      [
        {
          name: 'SP-Lapor',
          url: 'http://127.0.0.1:3000',
          extra_scope: ['http://api.lapor.id', 'http://cdn.lapor.id'],
          local_code: { app_root_path: 'D:/lapor', auto_git_branch: false },
          credentials: [{ role_label: 'Admin', username: 'admin' }],
        },
      ],
    ]);
    expect(saved).toHaveBeenCalledTimes(1);
  });

  it('asks for the start of the address and keeps what was typed', () => {
    const { el, field, type, press, createWebsite } = render();
    type('name', 'SP-Lapor');
    type('url', '127.0.0.1:3000');
    press('Simpan');
    expect(el.textContent).toContain('Awali alamat dengan http:// atau https://');
    expect(createWebsite).not.toHaveBeenCalled();
    expect([field('name').value, field('url').value]).toEqual(['SP-Lapor', '127.0.0.1:3000']);
  });

  it('creates one website when Simpan is pressed twice', () => {
    const { el, type, createWebsite, fixture } = render(new Subject());
    type('url', 'http://a.id');
    const save = [...el.querySelectorAll('button')].find((b) => b.textContent!.trim() === 'Simpan')!;
    save.click();
    save.click();
    fixture.detectChanges();
    expect(createWebsite).toHaveBeenCalledTimes(1);
  });

  it('leads to the website that already has this address', () => {
    const { el, type, press } = render(refusal(409, { error: "Alamat http://a.id/ sudah terdaftar sebagai 'A'.", website_id: 7 }));
    type('url', 'http://a.id');
    press('Simpan');
    expect(el.textContent).toContain("sudah terdaftar sebagai 'A'");
    expect(el.querySelector('a[href="/website/7"]')).not.toBeNull();
  });

  it('shows why it was refused and keeps every field', () => {
    const { el, field, type, press, saved } = render(refusal(400, { error: 'Isi peran akun uji, misalnya Admin.' }));
    type('url', 'http://a.id');
    press('Tambah akun uji');
    type('username', 'budi');
    press('Simpan');
    expect(el.textContent).toContain('Isi peran akun uji, misalnya Admin.');
    expect([field('url').value, field('username').value]).toEqual(['http://a.id', 'budi']);
    expect(saved).not.toHaveBeenCalled();
    press('Simpan'); // can be tried again
    expect(el.textContent).toContain('Isi peran akun uji');
  });
});
