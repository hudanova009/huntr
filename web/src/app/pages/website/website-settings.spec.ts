import { HttpErrorResponse } from '@angular/common/http';
import { Component } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { Router, provideRouter } from '@angular/router';
import { of, throwError } from 'rxjs';
import { HuntrApi, LocalCodeConfig, SshTargetConfig, TaskCredential } from '../../api/huntr-api';
import { WebsiteStore } from '../../core/website-store';
import { ConfirmService, Question } from '../../ui/confirm';
import { press, scan, site, textOf, type } from '../../testing';
import { WebsiteSettings } from './website-settings';

@Component({ template: '' })
class Blank {}

const refused = (status: number, error: object) => throwError(() => new HttpErrorResponse({ status, error }));
const SSH: SshTargetConfig = {
  website_id: 1,
  host: '10.0.0.5',
  port: 22,
  username: 'deploy',
  auth_type: 'password',
  has_secret: true,
  app_root_path: '/var/www',
  auto_git_branch: false,
};
const LOCAL: LocalCodeConfig = { website_id: 1, app_root_path: 'D:/app', auto_git_branch: true, created_at: '' };
const account = (over: Partial<TaskCredential>): TaskCredential => ({
  id: 4,
  website_id: 1,
  role_label: 'Admin',
  username: 'admin',
  has_password: true,
  login_url: '',
  has_auth_header: false,
  has_cookies: false,
  notes: '',
  updated_at: '',
  ...over,
});

describe('WebsiteSettings', () => {
  let api: Record<string, ReturnType<typeof vi.fn>>;
  let calls: string[];
  let yes: boolean;
  let ask: ReturnType<typeof vi.fn>;

  beforeEach(() => {
    calls = [];
    yes = true;
    ask = vi.fn(async (_q: Question) => yes);
    const ok = (name: string, answer: object = { ok: true }) =>
      vi.fn(() => {
        calls.push(name);
        return of(answer);
      });
    api = {
      activeScans: vi.fn(() => of()),
      getWebsite: vi.fn(() => of({ website: site({ scan_count: 2 }), scans: [scan(), scan({ id: 2 })] })),
      getWebsiteSsh: vi.fn(() => of({ ssh: null })),
      getWebsiteLocalCode: vi.fn(() => of({ local_code: null })),
      listWebsiteCredentials: vi.fn(() => of({ credentials: [] })),
      updateWebsite: ok('updateWebsite', { website: site() }),
      saveWebsiteSsh: ok('saveSsh', { ssh: SSH }),
      saveWebsiteLocalCode: ok('saveLocal', { local_code: LOCAL }),
      deleteWebsiteSsh: ok('deleteSsh'),
      deleteWebsiteLocalCode: ok('deleteLocal'),
      addWebsiteCredential: ok('addAccount'),
      deleteCredential: ok('deleteAccount'),
      deleteWebsite: ok('deleteWebsite'),
      captureScreenshot: ok('capture'),
      checkCodeSource: ok('check', { ok: true, message: 'Bisa dibaca', entries: [] }),
      runIdentityDiff: vi.fn(),
      screenshotUrl: vi.fn(() => '/gambar'),
    };
  });

  function open() {
    TestBed.configureTestingModule({
      providers: [
        provideRouter([{ path: '**', component: Blank }]),
        WebsiteStore,
        { provide: HuntrApi, useValue: api },
        { provide: ConfirmService, useValue: { ask } },
      ],
    });
    TestBed.inject(WebsiteStore).open(1);
    const fixture = TestBed.createComponent(WebsiteSettings);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const part = (name: string) => el.querySelector(`section.${name}`)!;
    const settle = async () => {
      await fixture.whenStable();
      fixture.detectChanges();
    };
    return { fixture, el, part, settle, text: (name: string) => textOf(part(name)) };
  }

  it('saves the name and address, then updates the page', () => {
    const { fixture, part, text } = open();
    type(fixture, 'name', 'Lapor');
    type(fixture, 'extra', 'https://api.test\n\n');
    press(fixture, 'Simpan', part('site'));
    expect(api['updateWebsite'].mock.calls).toEqual([[1, { name: 'Lapor', url: 'http://127.0.0.1:3000/', extra_scope: ['https://api.test'] }]]);
    expect(api['getWebsite']).toHaveBeenCalledTimes(2);
    expect(text('site')).toContain('Tersimpan');
  });

  it('points to the website that already has the address', () => {
    api['updateWebsite'].mockReturnValue(refused(409, { error: 'Alamat ini sudah dipakai.', website_id: 7 }));
    const { fixture, part, text } = open();
    press(fixture, 'Simpan', part('site'));
    expect(text('site')).toContain('Alamat ini sudah dipakai.');
    expect(part('site').querySelector('a[href="/website/7"]')).not.toBeNull();
  });

  it('refuses an address without http', () => {
    const { fixture, part, text } = open();
    type(fixture, 'url', 'contoh.id');
    press(fixture, 'Simpan', part('site'));
    expect(calls).toEqual([]);
    expect(text('site')).toContain('http://');
  });

  it('removes the folder only after the server was saved', () => {
    api['getWebsiteLocalCode'].mockReturnValue(of({ local_code: LOCAL }));
    api['getWebsiteSsh'].mockReturnValue(of({ ssh: SSH }));
    const { fixture, part } = open();
    press(fixture, 'Server (SSH)', part('code'));
    press(fixture, 'Simpan', part('code'));
    expect(calls).toEqual(['saveSsh', 'deleteLocal']);
  });

  it('keeps the folder when the server could not be saved', () => {
    api['getWebsiteLocalCode'].mockReturnValue(of({ local_code: LOCAL }));
    api['saveWebsiteSsh'].mockReturnValue(refused(400, { error: 'Sandi SSH wajib diisi.' }));
    const { fixture, part, text } = open();
    press(fixture, 'Server (SSH)', part('code'));
    press(fixture, 'Simpan', part('code'));
    expect(api['deleteWebsiteLocalCode']).not.toHaveBeenCalled();
    expect(text('code')).toContain('Sandi SSH wajib diisi.');
  });

  it('saves a folder and leaves the server settings alone', () => {
    api['getWebsiteSsh'].mockReturnValue(of({ ssh: SSH }));
    const { fixture, part } = open();
    press(fixture, 'Folder lokal', part('code'));
    type(fixture, 'folder', 'D:/baru');
    press(fixture, 'Simpan', part('code'));
    expect(calls).toEqual(['saveLocal']);
  });

  it('removes the code source only after a yes', async () => {
    api['getWebsiteLocalCode'].mockReturnValue(of({ local_code: LOCAL }));
    yes = false;
    const { fixture, part, settle } = open();
    press(fixture, 'Nanti saja', part('code'));
    press(fixture, 'Simpan', part('code'));
    await settle();
    expect(calls).toEqual([]);
    yes = true;
    press(fixture, 'Simpan', part('code'));
    await settle();
    expect(calls).toEqual(['deleteLocal', 'deleteSsh']);
  });

  it('checks a server with the password saved earlier', () => {
    api['getWebsiteSsh'].mockReturnValue(of({ ssh: SSH }));
    const { fixture, part } = open();
    press(fixture, 'Cek', part('code'));
    const [sent] = api['checkCodeSource'].mock.calls[0];
    expect([sent.website_id, sent.ssh.host, sent.ssh.secret]).toEqual([1, '10.0.0.5', '']);
  });

  it('adds test accounts and keeps the one that failed', () => {
    const { fixture, part, el, text } = open();
    api['addWebsiteCredential'].mockReturnValueOnce(of({})).mockReturnValueOnce(refused(400, { error: 'Alamat login tidak valid.' }));
    press(fixture, 'Tambah akun uji', part('accounts'));
    press(fixture, 'Tambah akun uji', part('accounts'));
    const users = [...el.querySelectorAll<HTMLInputElement>('[name="username"]')];
    users.forEach((input, i) => {
      input.value = `uji${i}`;
      input.dispatchEvent(new Event('input'));
    });
    fixture.detectChanges();
    press(fixture, 'Simpan', part('accounts'));
    expect(api['addWebsiteCredential'].mock.calls.map((c) => c[1].username)).toEqual(['uji0', 'uji1']);
    expect([...el.querySelectorAll<HTMLInputElement>('[name="username"]')].map((i) => i.value)).toEqual(['uji1']);
    expect(text('accounts')).toContain('Alamat login tidak valid.');
  });

  it('deletes a test account only after a yes', async () => {
    api['listWebsiteCredentials'].mockReturnValue(of({ credentials: [account({})] }));
    yes = false;
    const { fixture, part, settle } = open();
    press(fixture, 'Hapus akun ini', part('accounts'));
    await settle();
    expect(calls).toEqual([]);
    yes = true;
    press(fixture, 'Hapus akun ini', part('accounts'));
    await settle();
    expect(api['deleteCredential'].mock.calls).toEqual([[4]]);
  });

  it('deletes the website after telling what goes with it', async () => {
    const { fixture, part, settle } = open();
    await TestBed.inject(Router).navigateByUrl('/website/1/atur');
    press(fixture, 'Hapus website', part('danger'));
    await settle();
    const { message } = ask.mock.calls[0][0] as Question;
    expect(message).toContain('2 scan');
    expect(message).toContain('File proyek Anda tidak disentuh');
    await vi.waitFor(() => expect(TestBed.inject(Router).url).toBe('/'));
  });

  describe('comparing access', () => {
    const answer = {
      url: 'http://127.0.0.1:3000/api/admin/users',
      method: 'GET',
      guest_accessible: true,
      identical_cross_role_200: false,
      matrix: [
        { role: 'Guest (Unauthenticated)', guest: true, status: 200, body_len: 900 },
        { role: 'Admin (admin)', guest: false, status: 403, body_len: 12 },
      ],
    };

    it('marks what opens without logging in', () => {
      api['runIdentityDiff'].mockReturnValue(of(answer));
      const { fixture, part, el } = open();
      type(fixture, 'check-url', answer.url);
      press(fixture, 'Uji hak akses', part('accounts'));
      expect(api['runIdentityDiff'].mock.calls).toEqual([[3, { url: answer.url, method: 'GET', body: '' }]]);
      const rows = [...el.querySelectorAll('app-access-check tbody tr')].map(textOf);
      expect(rows[0]).toContain('Bisa dibuka tanpa login');
      expect(rows[1]).not.toContain('Bisa dibuka tanpa login');
    });

    it('needs one scan first', () => {
      api['getWebsite'].mockReturnValue(of({ website: site(), scans: [] }));
      const { el, text } = open();
      expect(text('accounts')).toContain('Jalankan scan sekali dulu.');
      expect(el.querySelector('[name="check-url"]')).toBeNull();
    });
  });
});
