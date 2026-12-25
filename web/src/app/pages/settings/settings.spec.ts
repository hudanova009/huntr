import { HttpErrorResponse } from '@angular/common/http';
import { TestBed } from '@angular/core/testing';
import { Router, provideRouter } from '@angular/router';
import { RouterTestingHarness } from '@angular/router/testing';
import { of, throwError } from 'rxjs';
import { HuntrApi, InterceptRule, LlmProfile, SkillRecord } from '../../api/huntr-api';
import { routes } from '../../app.routes';
import { ConfirmService, Question } from '../../ui/confirm';
import { press, textOf, type } from '../../testing';

const refused = (status: number, error: object) => throwError(() => new HttpErrorResponse({ status, error }));

const service = (over: Partial<LlmProfile> = {}): LlmProfile => ({
  id: 5,
  name: 'groq-free',
  format: 'openai',
  base_url: 'https://api.groq.com/openai/v1',
  model: 'openai/gpt-oss-120b',
  api_key_hint: 'gsk_…9x',
  priority: 100,
  is_default: true,
  context_window_k: 128,
  max_tokens: 8000,
  ...over,
});
const rule: InterceptRule = {
  id: 1,
  name: 'Jangan hapus file',
  tool_name: 'bash_exec',
  match_type: 'argv',
  pattern: '["git","push"]',
  action: 'deny',
  priority: 150,
  enabled: true,
};
const playbook = (over: Partial<SkillRecord> = {}): SkillRecord => ({
  id: 2,
  slug: 'xss',
  name: 'Uji XSS',
  category: 'Injection',
  content: '# XSS',
  enabled: true,
  is_builtin: true,
  updated_at: '',
  ...over,
});

describe('Settings', () => {
  let api: Record<string, ReturnType<typeof vi.fn>>;
  let yes: boolean;
  let ask: ReturnType<typeof vi.fn>;

  beforeEach(() => {
    localStorage.clear();
    yes = true;
    ask = vi.fn(async (_q: Question) => yes);
    api = {
      activeScans: vi.fn(() => of()),
      health: vi.fn(() => of({ llm_configured: true })),
      listWebsites: vi.fn(() => of({ websites: [] })),
      setLanguage: vi.fn((language: string) => of({ language })),
      listLlmProfiles: vi.fn(() => of({ profiles: [service()] })),
      upsertLlmProfile: vi.fn(() => of({ profile: service() })),
      updateLlmProfile: vi.fn(() => of({ profile: service() })),
      deleteLlmProfile: vi.fn(() => of({ ok: true })),
      testLlmProfile: vi.fn(() => of({ ok: true, reply: 'siap' })),
      fetchLlmModels: vi.fn(() => of({ models: ['model-a', 'model-b'] })),
      getEgressProfile: vi.fn(() =>
        of({ profile: { name: 'balanced', rps: 5, burst: 10, user_agent: 'Audit/1' }, stats: [{ host: 'contoh.id', sent: 7 }] }),
      ),
      setEgressProfile: vi.fn(() => of({})),
      getScanLimit: vi.fn(() => of({ limit: 2 })),
      setScanLimit: vi.fn((limit: number) => of({ limit })),
      listInterceptRules: vi.fn(() => of({ rules: [rule] })),
      createInterceptRule: vi.fn(() => of({ rule })),
      listSkills: vi.fn(() => of({ skills: [playbook(), playbook({ id: 3, slug: 'uji-api', name: 'Uji API', is_builtin: false, enabled: false })] })),
      createSkill: vi.fn(() => of({ skill: playbook() })),
      updateSkill: vi.fn(() => of({ skill: playbook() })),
      deleteSkill: vi.fn(() => of({ ok: true })),
      sendRawHttp: vi.fn(),
      runRaceHttp: vi.fn(),
    };
    TestBed.configureTestingModule({
      providers: [provideRouter(routes), { provide: HuntrApi, useValue: api }, { provide: ConfirmService, useValue: { ask } }],
    });
  });
  afterEach(() => localStorage.clear());

  async function open(url: string) {
    const { fixture } = await RouterTestingHarness.create(url);
    const el = fixture.nativeElement as HTMLElement;
    const settle = async () => {
      await fixture.whenStable();
      fixture.detectChanges();
    };
    return { fixture, el, settle, text: () => textOf(el), dialog: () => el.querySelector('dialog') };
  }

  it.each([
    ['/settings', '/pengaturan'],
    ['/wire-lab', '/pengaturan?tab=lab'],
    ['/findings', '/'],
    ['/tasks', '/'],
    ['/traffic', '/'],
    ['/approvals', '/'],
  ])('sends the old address %s to %s', async (from, to) => {
    await open(from);
    expect(TestBed.inject(Router).url).toBe(to);
  });

  it('starts with the AI services and changes tab by address', async () => {
    const { fixture, settle, text } = await open('/pengaturan');
    expect(text()).toContain('groq-free');
    press(fixture, 'Aturan persetujuan');
    await settle();
    expect(TestBed.inject(Router).url).toBe('/pengaturan?tab=aturan');
    expect(text()).toContain('Jangan hapus file');
  });

  describe('language', () => {
    it('changes the whole page at once', async () => {
      const { fixture, text } = await open('/pengaturan?tab=bahasa');
      press(fixture, 'English');
      expect(api['setLanguage'].mock.calls).toEqual([['en']]);
      expect(text()).toContain('AI services');
      expect(text()).not.toContain('Layanan AI');
    });

    it('goes back when it could not be saved', async () => {
      api['setLanguage'].mockReturnValue(refused(500, { error: 'Basis data terkunci.' }));
      const { fixture, text, el } = await open('/pengaturan?tab=bahasa');
      press(fixture, 'English');
      fixture.detectChanges();
      expect(text()).toContain('Layanan AI');
      expect(textOf(el.querySelector('.select-card.selected')!)).toContain('Bahasa Indonesia');
    });
  });

  describe('AI services', () => {
    it('adds a local service without a key', async () => {
      const { fixture, dialog } = await open('/pengaturan');
      const before = api['health'].mock.calls.length;
      press(fixture, 'Tambah layanan AI');
      press(fixture, 'Ollama', dialog());
      expect(dialog()!.querySelector('[name="key"]')).toBeNull();
      type(fixture, 'model', 'qwen3:8b');
      press(fixture, 'Simpan', dialog());
      const [sent] = api['upsertLlmProfile'].mock.calls[0];
      expect(sent).toMatchObject({ name: 'local-ollama', format: 'ollama', base_url: 'http://127.0.0.1:11434/v1', model: 'qwen3:8b', api_key: '', is_default: false });
      expect(dialog()).toBeNull();
      expect(api['listLlmProfiles']).toHaveBeenCalledTimes(2);
      expect(api['health'].mock.calls.length).toBe(before + 1); // the warning in the top bar follows
    });

    it('never saves over another service', async () => {
      const { fixture, dialog, el } = await open('/pengaturan');
      press(fixture, 'Tambah layanan AI');
      press(fixture, 'Groq', dialog());
      expect(el.querySelector<HTMLInputElement>('[name="service-name"]')!.value).toBe('groq-free-2');
      type(fixture, 'service-name', 'groq-free');
      press(fixture, 'Simpan', dialog());
      expect(api['upsertLlmProfile']).not.toHaveBeenCalled();
      expect(textOf(dialog()!)).toContain('sudah dipakai');
    });

    it('forgets a typed key when another provider is chosen', async () => {
      const { fixture, dialog, el } = await open('/pengaturan');
      press(fixture, 'Tambah layanan AI');
      press(fixture, 'Groq', dialog());
      type(fixture, 'key', 'kunci-uji');
      press(fixture, 'Google Gemini', dialog());
      expect(el.querySelector<HTMLInputElement>('[name="key"]')!.value).toBe('');
    });

    it('changes a service without losing its key and limits', async () => {
      const { fixture, dialog } = await open('/pengaturan');
      press(fixture, 'Ubah');
      type(fixture, 'service-name', 'groq-utama');
      press(fixture, 'Ambil daftar model', dialog());
      expect(api['fetchLlmModels'].mock.calls[0][0]).toMatchObject({ profile_name: 'groq-free', api_key: '' });
      press(fixture, 'Simpan', dialog());
      expect(api['updateLlmProfile'].mock.calls[0]).toMatchObject([
        5,
        { name: 'groq-utama', api_key: '', context_window_k: 128, max_tokens: 8000, priority: 100, is_default: true },
      ]);
    });

    it('keeps the form open and says why saving failed', async () => {
      api['upsertLlmProfile'].mockReturnValue(refused(400, { error: 'Alamat layanan tidak valid.' }));
      const { fixture, dialog } = await open('/pengaturan');
      press(fixture, 'Tambah layanan AI');
      press(fixture, 'Simpan', dialog());
      expect(textOf(dialog()!)).toContain('Alamat layanan tidak valid.');
    });

    it('shows whether a service answers', async () => {
      const { fixture, text } = await open('/pengaturan');
      press(fixture, 'Tes koneksi');
      expect(text()).toContain('siap');
      api['testLlmProfile'].mockReturnValue(refused(502, { error: 'Kuota habis.' }));
      press(fixture, 'Tes koneksi');
      expect(text()).toContain('Kuota habis.');
    });

    it('deletes a service only after a yes', async () => {
      const { fixture, settle } = await open('/pengaturan');
      yes = false;
      press(fixture, 'Hapus');
      await settle();
      expect(api['deleteLlmProfile']).not.toHaveBeenCalled();
      yes = true;
      press(fixture, 'Hapus');
      await settle();
      expect(api['deleteLlmProfile'].mock.calls).toEqual([[5]]);
    });
  });

  it('changes the speed and keeps the user agent', async () => {
    const { fixture, text, el } = await open('/pengaturan?tab=kecepatan');
    expect(textOf(el.querySelector('.select-card.selected')!)).toContain('Seimbang');
    expect(text()).toContain('contoh.id');
    press(fixture, 'Pelan');
    expect(api['setEgressProfile'].mock.calls).toEqual([['quiet', 'Audit/1']]);
  });

  it('changes how many scans run at the same time', async () => {
    const { fixture, text, el } = await open('/pengaturan?tab=kecepatan');
    const chosen = () => [...el.querySelectorAll('app-scan-limit [aria-pressed="true"]')].map(textOf);
    expect([...el.querySelectorAll('app-scan-limit .segmented button')].map(textOf)).toEqual(['1', '2', '3', '4']);
    expect([chosen(), text().includes('kuota AI yang sama')]).toEqual([['2'], true]);
    const before = api['activeScans'].mock.calls.length;
    press(fixture, '3', el.querySelector('app-scan-limit'));
    expect(api['setScanLimit'].mock.calls).toEqual([[3]]);
    expect([chosen(), textOf(el.querySelector('app-scan-limit')!).includes('Tersimpan')]).toEqual([['3'], true]);
    expect(api['activeScans'].mock.calls.length).toBe(before + 1); // buttons that start a scan follow

    api['setScanLimit'].mockReturnValue(throwError(() => new HttpErrorResponse({ status: 500 })));
    press(fixture, '4', el.querySelector('app-scan-limit'));
    expect([chosen(), textOf(el.querySelector('app-scan-limit')!).includes('Tersimpan')]).toEqual([['3'], false]);
  });

  describe('approval rules', () => {
    it('adds a rule for a command and shows the new list', async () => {
      const { fixture, text } = await open('/pengaturan?tab=aturan');
      expect(text()).toContain('git push');
      type(fixture, 'rule-name', 'Tanya sebelum hapus');
      type(fixture, 'pattern', ' docker  rm ');
      press(fixture, 'Simpan aturan');
      expect(api['createInterceptRule'].mock.calls[0][0]).toMatchObject({
        name: 'Tanya sebelum hapus',
        tool_name: 'bash_exec',
        match_type: 'argv',
        pattern: '["docker","rm"]',
        action: 'ask',
      });
      expect(api['listInterceptRules']).toHaveBeenCalledTimes(2);
    });

    it('refuses a command with options, which would block every command', async () => {
      const { fixture, text } = await open('/pengaturan?tab=aturan');
      type(fixture, 'rule-name', 'Hapus');
      type(fixture, 'pattern', 'rm -rf');
      press(fixture, 'Simpan aturan');
      expect(api['createInterceptRule']).not.toHaveBeenCalled();
      expect(text()).toContain('tanpa opsi');
    });
  });

  describe('playbooks', () => {
    it('turns one off', async () => {
      const { fixture } = await open('/pengaturan?tab=panduan');
      press(fixture, 'Nonaktifkan');
      expect(api['updateSkill'].mock.calls).toEqual([[2, { name: 'Uji XSS', category: 'Injection', content: '# XSS', enabled: false }]]);
    });

    it('never replaces another playbook with a new one', async () => {
      const { fixture, dialog } = await open('/pengaturan?tab=panduan');
      press(fixture, 'Tambah panduan');
      type(fixture, 'playbook-name', 'Uji API!');
      type(fixture, 'playbook-content', '# Langkah');
      press(fixture, 'Simpan', dialog());
      expect(api['createSkill'].mock.calls[0][0]).toMatchObject({ slug: 'uji-api-2', name: 'Uji API!', enabled: true });
      expect(api['listSkills']).toHaveBeenCalledTimes(2);
    });
  });

  describe('lab', () => {
    it('sends a request and shows the exact answer', async () => {
      api['sendRawHttp'].mockReturnValue(of({ result: { status_code: 200, raw_response_head: 'HTTP/1.1 200 OK', body: 'halo', duration_ms: 4 } }));
      const { fixture, text } = await open('/pengaturan?tab=lab');
      type(fixture, 'lab-url', 'http://127.0.0.1:3000/');
      type(fixture, 'lab-headers', 'X-Uji: a:b\n\nX-Dua: 2');
      press(fixture, 'Kirim');
      expect(api['sendRawHttp'].mock.calls[0][0]).toMatchObject({
        url: 'http://127.0.0.1:3000/',
        headers: [
          { name: 'X-Uji', value: 'a:b' },
          { name: 'X-Dua', value: '2' },
        ],
      });
      expect(text()).toContain('HTTP/1.1 200 OK');
      expect(text()).toContain('halo');
    });

    it('counts the answers of requests sent together', async () => {
      api['runRaceHttp'].mockReturnValue(of({ result: { count: 5, status_distribution: { 200: 3, 409: 2 }, time_window_ms: 9, attempts: [] } }));
      const { fixture, text } = await open('/pengaturan?tab=lab');
      type(fixture, 'lab-url', 'http://127.0.0.1:3000/');
      press(fixture, 'Kirim serentak');
      expect(api['runRaceHttp'].mock.calls[0][0].count).toBe(5);
      expect(text()).toContain('3 × 200');
      expect(text()).toContain('2 × 409');
    });
  });
});
