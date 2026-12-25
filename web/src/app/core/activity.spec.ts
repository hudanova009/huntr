import { ActivityRecord } from '../api/huntr-api';
import { en } from '../i18n/en';
import { id } from '../i18n/id';
import { describeActivity } from './activity';

const SITE = 'http://127.0.0.1:3000/';

function act(tool: string | undefined, args: object | string, over: Partial<ActivityRecord> = {}): ActivityRecord {
  const detail = typeof args === 'string' ? args : JSON.stringify(args);
  return {
    id: 1,
    exploration_id: 3,
    kind: 'tool_use',
    tool,
    is_error: false,
    summary: `${tool}(…)`,
    detail,
    input_tokens: 0,
    output_tokens: 0,
    created_at: '',
    ...over,
  };
}
const text = (a: ActivityRecord, t: typeof id | typeof en = id) => describeActivity(t as typeof id, a, SITE)?.text ?? null;

describe('describeActivity', () => {
  it('says what the AI does in plain words', () => {
    expect(text(act('web_fetch', { url: 'http://127.0.0.1:3000/search?q=%27%20OR%201' }))).toBe("Mencoba GET /search?q=' OR 1");
    expect(text(act('raw_http', { url: 'http://127.0.0.1:3000/login', method: 'POST' }))).toBe('Mencoba POST /login');
    expect(text(act('raw_http', { url: 'https://api.example.test/v1', method: null }))).toBe('Mencoba GET api.example.test/v1');
    expect(text(act('browser_navigate', { url: 'http://127.0.0.1:3000/profile' }))).toBe('Membuka /profile di browser');
    expect(text(act('add_intent', { summary: 'Uji login' }))).toBe('Merencanakan: Uji login');
    expect(text(act('insert_assets', { assets: [{}, {}] }))).toBe('Mencatat 2 halaman atau endpoint');
    expect(text(act('report_finding', { name: 'SQL Injection' }))).toBe('Menemukan celah: SQL Injection');
  });

  it('speaks the chosen language', () => {
    expect(text(act('browser_navigate', { url: 'http://127.0.0.1:3000/profile' }), en)).toBe('Opening /profile in the browser');
    expect(text(act('insert_assets', { assets: [{}] }), en)).toBe('Recorded 1 page or endpoint');
  });

  it('leaves out bookkeeping and answers', () => {
    expect(text(act('graph_overview', {}))).toBeNull();
    expect(text(act('todo_write', { items: [] }))).toBeNull();
    expect(text(act('web_fetch', '{"status":200}', { kind: 'tool_result' }))).toBeNull();
    expect(text(act(undefined, 'pikiran AI', { kind: 'assistant' }))).toBeNull();
  });

  it('explains a busy AI service and shows other problems', () => {
    const busy = describeActivity(id, act(undefined, '', { kind: 'error', is_error: true, summary: 'OpenAI HTTP 429 Too Many Requests: {"error"' }), SITE)!;
    expect([busy.text, busy.tone]).toEqual(['Layanan AI sedang membatasi permintaan. HUNTR mencoba lagi otomatis.', 'warn']);
    const broken = describeActivity(id, act(undefined, '', { kind: 'error', is_error: true, summary: 'Kunci salah' }), SITE)!;
    expect([broken.text, broken.tone]).toEqual(['Kunci salah', 'bad']);
  });

  it('survives details that were cut off', () => {
    expect(text(act('web_fetch', '{"url":"http://127.0.0.1'))).toBeNull();
    expect(text(act('web_fetch', { url: 'bukan alamat' }))).toBe('Mencoba GET bukan alamat');
    expect(text(act('web_fetch', { url: 'http://127.0.0.1:3000/a%zz' }))).toBe('Mencoba GET /a%zz');
  });

  it('shows messages HUNTR wrote itself', () => {
    expect(text(act(undefined, '', { kind: 'applied', summary: 'Perbaikan diterapkan' }))).toBe('Perbaikan diterapkan');
  });
});
