import { ActivityRecord } from '../api/huntr-api';
import { Dict } from '../i18n/id';
import { IconName } from '../ui/icon';

export interface ActivityLine {
  icon: IconName;
  text: string;
  tone?: 'ok' | 'warn' | 'bad';
}

/** Path on the tested website, with the host only when it is another one. */
function shortUrl(value: unknown, siteUrl: string): string {
  const raw = String(value ?? '');
  try {
    const url = new URL(raw);
    const path = url.pathname + url.search;
    const readable = (() => {
      try {
        return decodeURIComponent(path.replace(/\+/g, ' '));
      } catch {
        return path;
      }
    })();
    const sameHost = URL.canParse(siteUrl) && new URL(siteUrl).host === url.host;
    return sameHost ? readable : url.host + readable;
  } catch {
    return raw;
  }
}

function parse(detail: string | undefined): Record<string, unknown> | null {
  try {
    const value = JSON.parse(detail ?? '');
    return value && typeof value === 'object' ? value : null;
  } catch {
    return null; // long details are cut off when stored
  }
}

/** One record in plain words; null for bookkeeping that says nothing to a person. */
export function describeActivity(t: Dict, a: ActivityRecord, siteUrl: string): ActivityLine | null {
  const w = t.activity;
  if (a.kind === 'error') {
    const summary = a.summary ?? '';
    if (/\b429\b|rate.?limit|\b503\b/i.test(summary)) return { icon: 'clock', text: w.busy, tone: 'warn' };
    return { icon: 'alert', text: summary.slice(0, 300), tone: 'bad' };
  }
  if (a.kind === 'budget') return { icon: 'alert', text: w.budget, tone: 'warn' };
  if (['tool_result', 'assistant', 'result'].includes(a.kind)) return null;
  if (a.kind !== 'tool_use') return a.summary ? { icon: 'sparkles', text: a.summary } : null;

  const args = parse(a.detail);
  if (!args) return null;
  const url = shortUrl(args['url'], siteUrl);
  const text = (key: string) => String(args[key] ?? '');
  const size = (key: string) => (Array.isArray(args[key]) ? args[key].length : 1);
  switch (a.tool) {
    case 'set_goals':
      return { icon: 'target', text: w.goals(size('goals')) };
    case 'prove_goal':
      return { icon: 'check', text: w.goalMet(text('reason')), tone: 'ok' };
    case 'add_intent':
      return { icon: 'list', text: w.plan(text('summary')) };
    case 'web_fetch':
    case 'raw_http':
      return { icon: 'traffic', text: w.request(text('method') || 'GET', url) };
    case 'race_http':
      return { icon: 'traffic', text: w.race(url) };
    case 'identity_diff':
      return { icon: 'user', text: w.identities(url) };
    case 'auth_login':
      return { icon: 'key', text: w.login };
    case 'browser_navigate':
      return { icon: 'browser', text: w.open(url) };
    case 'browser_click':
      return { icon: 'browser', text: w.click };
    case 'browser_fill':
      return { icon: 'browser', text: w.fill };
    case 'bash_exec':
      return { icon: 'code', text: w.command(text('command')) };
    case 'insert_assets':
      return { icon: 'layers', text: w.assets(size('assets')) };
    case 'record_fact':
      return { icon: 'info', text: w.fact(text('summary')) };
    case 'report_finding':
    case 'report_functional_bug':
      return { icon: 'shield', text: w.found(text('name')), tone: 'bad' };
    case 'verify_finding':
      return text('outcome') === 'verified'
        ? { icon: 'check', text: w.verified(text('finding_id')), tone: 'ok' }
        : { icon: 'search', text: w.notVerified(text('finding_id')) };
    case 'remote_read_file':
      return { icon: 'file', text: w.read(text('file_path')) };
    case 'remote_search_code':
      return { icon: 'search', text: w.searchCode(text('query')) };
    case 'propose_code_patch':
      return { icon: 'code', text: w.patch(text('file_path')) };
    default:
      return null;
  }
}
