import { Component, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { Subject, of } from 'rxjs';
import { HavenApi } from '../api/haven-api';
import { CodeSourceForm, codeSourcePayload, emptyCodeSource } from './code-source-form';

@Component({
  imports: [CodeSourceForm],
  template: `<app-code-source-form [(value)]="value" [websiteId]="7" [hasSavedSecret]="true" />`,
})
class Host {
  readonly value = signal(emptyCodeSource());
}

describe('CodeSourceForm', () => {
  function render(checkCodeSource: ReturnType<typeof vi.fn>) {
    TestBed.configureTestingModule({ providers: [{ provide: HavenApi, useValue: { checkCodeSource } }] });
    const fixture = TestBed.createComponent(Host);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const type = (name: string, value: string) => {
      const input = el.querySelector<HTMLInputElement>(`[name=${name}]`)!;
      input.value = value;
      input.dispatchEvent(new Event('input'));
      fixture.detectChanges();
    };
    const press = (text: string) => {
      [...el.querySelectorAll('button')].find((b) => b.textContent!.includes(text))!.click();
      fixture.detectChanges();
    };
    return { fixture, el, type, press };
  }

  it('sends only the chosen kind', () => {
    const { fixture, type, press } = render(vi.fn());
    const payload = () => codeSourcePayload(fixture.componentInstance.value());
    expect(payload()).toEqual({});
    press('Server (SSH)');
    type('host', '10.0.0.5');
    press('Folder lokal');
    type('folder', 'D:/proyek');
    expect(payload()).toEqual({ local_code: { app_root_path: 'D:/proyek', auto_git_branch: false } });
    press('Nanti saja');
    expect(payload()).toEqual({});
    press('Server (SSH)');
    expect(payload().ssh?.host).toBe('10.0.0.5');
  });

  it('shows what is in the folder, or why it cannot be read', () => {
    const check = vi.fn(() => of({ ok: true, message: 'Folder kode bisa dibaca.', entries: ['server.js'] }));
    const { el, type, press } = render(check);
    press('Folder lokal');
    type('folder', 'D:/proyek');
    press('Cek');
    expect(check).toHaveBeenCalledWith({ website_id: 7, local_code: { app_root_path: 'D:/proyek', auto_git_branch: false } });
    expect(el.textContent).toContain('server.js');

    check.mockReturnValue(of({ ok: false, message: 'Folder tidak ditemukan.', entries: [] }));
    press('Cek');
    expect(el.textContent).toContain('Folder tidak ditemukan.');
    type('folder', 'D:/lain');
    expect(el.textContent).not.toContain('Folder tidak ditemukan.');
  });

  it('ignores an answer about a folder that was changed meanwhile', () => {
    const answer = new Subject<{ ok: boolean; message: string; entries: string[] }>();
    const { fixture, el, type, press } = render(vi.fn(() => answer));
    press('Folder lokal');
    type('folder', 'D:/a');
    press('Cek');
    type('folder', 'D:/b');
    answer.next({ ok: true, message: 'Folder kode bisa dibaca.', entries: ['milik-a.js'] });
    fixture.detectChanges();
    expect(el.textContent).not.toContain('milik-a.js');
  });

  it('says that a saved SSH secret can stay empty', () => {
    const { el, press } = render(vi.fn());
    press('Server (SSH)');
    expect(el.querySelector<HTMLInputElement>('[name=secret]')!.placeholder).toContain('Tersimpan');
  });
});
