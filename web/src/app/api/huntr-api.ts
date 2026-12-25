import { HttpClient } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';
import { Observable } from 'rxjs';
import { quietly } from '../core/quiet';

export interface HealthResponse {
  status: string;
  name: string;
  version: string;
  llm_configured: boolean;
  noise_profile: string;
  untrusted_boundary: boolean;
  oob_enabled: boolean;
  counts: {
    tasks: number;
    findings: number;
    assets: number;
    pending_approvals: number;
  };
}

export interface TaskProgress {
  percent: number;
  phase: string;
  met_goals: number;
  total_goals: number;
  done_intents: number;
  total_intents: number;
  running_intents: number;
  facts_count: number;
  findings_count: number;
  assets_count: number;
}

export interface TaskRecord {
  id: number;
  website_id: number;
  scan_type: string;
  title: string;
  description: string;
  goal: string;
  status: string;
  target_gate: boolean;
  turbo_mode: boolean;
  llm_rotate: boolean;
  round_no: number;
  created_at: string;
  updated_at: string;
  progress?: TaskProgress;
  verification_status?: string;
  verification_summary?: string;
  verified_at?: string | null;
  /** Why the search ended; empty while it goes on and for scans of older versions. */
  end_reason?: 'goals_met' | 'nothing_left' | 'budget' | 'owner' | '';
  /** The owner paused only the fixes. */
  fixes_paused?: boolean;
  fixes?: FixCounts;
  /** Fixes of this scan now in the project files; undo needs the scan to exist. */
  applied_patches?: number;
  pending_approvals?: number;
}

/** A scan HUNTR works on now, as listed in the top bar. */
export interface ActiveScan extends TaskRecord {
  website_name: string;
  /** False for a finished scan whose fixes are still being prepared. */
  active: boolean;
}

/** How far the fixes of a scan are. */
export interface FixCounts {
  total: number;
  ready: number;
  failed: number;
  /** Queued or being prepared. */
  pending: number;
  /** Fixes being tested again. */
  retesting: number;
}

/** The fix HUNTR prepares for a finding. */
export interface FixJob {
  finding_id: number;
  state: 'queued' | 'working' | 'ready' | 'failed';
  /** Why it failed, or what a queued one waits for. */
  error: string;
  /** What to know about a ready one; "restart" when the code already has the fix. */
  note: string;
  updated_at: string;
}

export interface FindingVerification {
  id: number;
  finding_id: number;
  task_id: number;
  role_label: string;
  outcome: 'verified' | 'not_reproduced' | 'skipped' | 'blocked' | string;
  notes: string;
  evidence_url: string;
  traffic_id?: string | null;
  screenshot_b64: string;
  created_at: string;
}

export interface ExplorationNode {
  id: number;
  exploration_id: number;
  kind: string;
  payload: Record<string, unknown>;
  priority: number;
  state: string;
  origin?: string;
  owner?: string;
  blocked_reason?: string;
  created_at: string;
}

/** A foxguard static lead (dugaan): unproven until reproduced live. */
export interface StaticLead {
  id: number;
  status: string | null;
  vuln_class: string | null;
  route: string | null;
  file: string | null;
  line: number | null;
  rule_id: string | null;
  severity: string | null;
  summary: string | null;
  confirmed_by: number | null;
}

export interface StaticLeadsResponse {
  map: { summary?: string; detail?: string } | null;
  leads: StaticLead[];
  counts: { total?: number; terbukti?: number; belum_terbukti?: number };
}

export interface ActivityRecord {
  id: number;
  exploration_id: number;
  node_id?: number;
  worker?: string;
  kind: string;
  tool?: string;
  is_error: boolean;
  summary?: string;
  detail?: string;
  input_tokens: number;
  output_tokens: number;
  created_at: string;
}

export interface FindingRecord {
  id: number;
  exploration_id: number;
  name: string;
  vuln_class: string;
  severity: string;
  confidence: string;
  proof_basis: string;
  status: string;
  verification_status: string;
  /** The earlier scan its status was taken over from; null once decided here. */
  carried_from?: number | null;
  summary: string;
  poc: string;
  measured_impact: string;
  remediation: string;
  finding_type?: string;
  /** Browser checks, only when asked for one scan. */
  verifications?: Pick<FindingVerification, 'outcome' | 'role_label' | 'notes' | 'evidence_url'>[];
  /** Only when asked for one scan; null when no fix was asked for. */
  fix?: FixJob | null;
  created_at: string;
}

/** A scan next to the finished one of the same kind before it. */
export interface ScanComparison {
  base: { id: number; created_at: string } | null;
  /** Only then can anything count as no longer seen. */
  finished: boolean;
  /** By finding id; empty without a base. */
  labels: Record<number, 'new' | 'still'>;
  gone: FindingRecord[];
}

export interface DiffLine {
  kind: 'context' | 'delete' | 'insert';
  old_line?: number;
  new_line?: number;
  text: string;
}

export interface FindingPatchRecord {
  id: number;
  finding_id: number;
  exploration_id: number;
  file_path: string;
  root_cause: string;
  original_code: string;
  patched_code: string;
  unified_diff: string;
  search_block: string;
  replace_block: string;
  diff_lines?: DiffLine[];
  status: string;
  backup_path: string;
  retest_state: '' | 'running' | 'closed' | 'open' | 'unsure';
  retest_result: string;
  /** The other findings this fix counts for. */
  shared_with: number[];
  /** The code changed, so this proposal no longer fits. */
  stale: boolean;
  created_at: string;
}

export interface SkillRecord {
  id: number;
  slug: string;
  name: string;
  category: string;
  content: string;
  enabled: boolean;
  is_builtin: boolean;
  updated_at: string;
}

export interface TaskCredential {
  id: number;
  website_id: number;
  role_label: string;
  username: string;
  has_password: boolean;
  login_url: string;
  has_auth_header: boolean;
  has_cookies: boolean;
  notes: string;
  updated_at: string;
}

export interface SshTargetConfig {
  website_id: number;
  host: string;
  port: number;
  username: string;
  auth_type: string;
  has_secret: boolean;
  app_root_path: string;
  auto_git_branch: boolean;
  updated_at?: string;
}

export interface LocalCodeConfig {
  website_id: number;
  app_root_path: string;
  auto_git_branch: boolean;
  created_at?: string;
}

export interface CodeSourceSummary {
  configured: boolean;
  kind: 'local' | 'ssh' | 'none';
  root: string;
}

export type Severity = 'Critical' | 'High' | 'Medium' | 'Low' | 'Info';

export interface WebsiteRecord {
  id: number;
  name: string;
  url: string;
  extra_scope: string[];
  has_screenshot: boolean;
  screenshot_at: string | null;
  screenshot_error: string;
  created_at: string;
  updated_at: string;
}

export interface WebsiteSummary extends WebsiteRecord {
  screenshot_pending: boolean;
  scan_count: number;
  last_scan: TaskRecord | null;
  open_findings: Record<Severity, number>;
  code_source: CodeSourceSummary;
}

export interface LocalCodeInput {
  app_root_path: string;
  auto_git_branch: boolean;
}

export interface SshInput {
  host: string;
  port: number;
  username: string;
  auth_type: string;
  secret: string;
  app_root_path: string;
  auto_git_branch: boolean;
}

export interface CredentialInput {
  role_label: string;
  username?: string;
  password?: string;
  login_url?: string;
  auth_header?: string;
  cookies?: string;
  notes?: string;
}

export interface WebsiteInput {
  name: string;
  url: string;
  extra_scope?: string[];
}

export interface BrowserState {
  active: boolean;
  url: string;
  title: string;
  takeover: boolean;
  headed?: boolean;
  actions: { action: string; detail: string; at: string }[];
  network: { method: string; url: string; status: number; resource_type: string }[];
  screenshot_b64: string;
}

export interface IdentityDiffResult {
  url: string;
  method: string;
  guest_accessible: boolean;
  identical_cross_role_200: boolean;
  matrix: {
    role: string;
    guest?: boolean;
    status: number;
    body_len?: number;
    body_hash?: string;
    traffic_id?: string;
    preview?: string;
    error?: string;
  }[];
}

export interface TrafficExchange {
  id: string;
  task_id?: number;
  method: string;
  url: string;
  host: string;
  status_code: number;
  content_type: string;
  req_head: string;
  resp_head: string;
  req_len: number;
  resp_len: number;
  duration_ms: number;
  captured_at: string;
}

export interface InterceptRule {
  id: number;
  name: string;
  tool_name: string;
  match_type: string;
  pattern: string;
  action: string;
  priority: number;
  enabled: boolean;
}

export interface PendingApproval {
  id: number;
  exploration_id?: number;
  agent_name: string;
  tool_name: string;
  input_json: string;
  reason: string;
  status: string;
  decided_by?: string;
  created_at: string;
}

export interface LlmProfile {
  id: number;
  name: string;
  format: string;
  base_url: string;
  model: string;
  api_key_hint: string;
  priority: number;
  is_default: boolean;
  context_window_k: number;
  max_tokens: number;
}

export interface LlmProfileInput {
  name: string;
  format: string;
  base_url: string;
  model: string;
  /** Empty keeps the saved key. */
  api_key: string;
  priority: number;
  is_default: boolean;
  context_window_k?: number;
  max_tokens?: number;
}

export interface RawHttpResult {
  status_line: string;
  status_code: number;
  raw_response_head: string;
  body: string;
  duration_ms: number;
  error?: string | null;
}

export interface RaceResult {
  count: number;
  status_distribution: Record<string, number>;
  time_window_ms: number;
  attempts: RawHttpResult[];
}

@Injectable({ providedIn: 'root' })
export class HuntrApi {
  private readonly http = inject(HttpClient);
  private readonly baseUrl =
    typeof window !== 'undefined' && window.location.port === '4200'
      ? 'http://127.0.0.1:8787/api'
      : '/api';

  health(): Observable<HealthResponse> {
    return this.http.get<HealthResponse>(`${this.baseUrl}/health`, quietly());
  }

  getLanguage(): Observable<{ language: 'id' | 'en' }> {
    return this.http.get<{ language: 'id' | 'en' }>(`${this.baseUrl}/language`, quietly());
  }

  setLanguage(language: 'id' | 'en'): Observable<{ language: 'id' | 'en' }> {
    return this.http.put<{ language: 'id' | 'en' }>(`${this.baseUrl}/language`, { language });
  }

  // Websites
  listWebsites(): Observable<{ websites: WebsiteSummary[] }> {
    return this.http.get<{ websites: WebsiteSummary[] }>(`${this.baseUrl}/websites`, quietly());
  }

  /** Changes with every new picture, so the browser never shows an old one. */
  screenshotUrl(site: WebsiteRecord): string {
    return `${this.baseUrl}/websites/${site.id}/screenshot?v=${encodeURIComponent(site.screenshot_at ?? '')}`;
  }

  /** Starts taking the picture; the website reports `screenshot_pending` until it is done. */
  captureScreenshot(id: number): Observable<unknown> {
    return this.http.post(`${this.baseUrl}/websites/${id}/screenshot`, null);
  }

  getWebsite(id: number): Observable<{ website: WebsiteSummary; scans: TaskRecord[] }> {
    return this.http.get<{ website: WebsiteSummary; scans: TaskRecord[] }>(
      `${this.baseUrl}/websites/${id}`,
      quietly(),
    );
  }

  createWebsite(
    payload: WebsiteInput & {
      local_code?: LocalCodeInput;
      ssh?: SshInput;
      credentials?: CredentialInput[];
    },
  ): Observable<{ website: WebsiteSummary }> {
    return this.http.post<{ website: WebsiteSummary }>(`${this.baseUrl}/websites`, payload, quietly());
  }

  updateWebsite(id: number, payload: WebsiteInput): Observable<{ website: WebsiteSummary }> {
    return this.http.put<{ website: WebsiteSummary }>(`${this.baseUrl}/websites/${id}`, payload, quietly());
  }

  activeScans(): Observable<{ limit: number; scans: ActiveScan[] }> {
    return this.http.get<{ limit: number; scans: ActiveScan[] }>(`${this.baseUrl}/active-scans`, quietly());
  }

  deleteWebsite(id: number): Observable<{ ok: boolean }> {
    return this.http.delete<{ ok: boolean }>(`${this.baseUrl}/websites/${id}`);
  }

  createWebsiteScan(
    id: number,
    payload: {
      title: string;
      goal: string;
      scan_type: string;
      description?: string;
      target_gate?: boolean;
      turbo_mode?: boolean;
      llm_rotate?: boolean;
      auto_start?: boolean;
    },
  ): Observable<{ task: TaskRecord }> {
    return this.http.post<{ task: TaskRecord }>(`${this.baseUrl}/websites/${id}/scans`, payload, quietly());
  }

  getWebsiteSsh(id: number): Observable<{ ssh: SshTargetConfig | null }> {
    return this.http.get<{ ssh: SshTargetConfig | null }>(`${this.baseUrl}/websites/${id}/ssh`, quietly());
  }

  saveWebsiteSsh(id: number, payload: SshInput): Observable<{ ssh: SshTargetConfig }> {
    return this.http.put<{ ssh: SshTargetConfig }>(`${this.baseUrl}/websites/${id}/ssh`, payload, quietly());
  }

  deleteWebsiteSsh(id: number): Observable<{ ok: boolean }> {
    return this.http.delete<{ ok: boolean }>(`${this.baseUrl}/websites/${id}/ssh`, quietly());
  }

  getWebsiteLocalCode(id: number): Observable<{ local_code: LocalCodeConfig | null }> {
    return this.http.get<{ local_code: LocalCodeConfig | null }>(
      `${this.baseUrl}/websites/${id}/local-code`,
      quietly(),
    );
  }

  saveWebsiteLocalCode(
    id: number,
    payload: LocalCodeInput,
  ): Observable<{ local_code: LocalCodeConfig }> {
    return this.http.put<{ local_code: LocalCodeConfig }>(
      `${this.baseUrl}/websites/${id}/local-code`,
      payload,
      quietly(),
    );
  }

  deleteWebsiteLocalCode(id: number): Observable<{ ok: boolean }> {
    return this.http.delete<{ ok: boolean }>(`${this.baseUrl}/websites/${id}/local-code`, quietly());
  }

  listWebsiteCredentials(id: number): Observable<{ credentials: TaskCredential[] }> {
    return this.http.get<{ credentials: TaskCredential[] }>(
      `${this.baseUrl}/websites/${id}/credentials`,
      quietly(),
    );
  }

  addWebsiteCredential(
    id: number,
    payload: CredentialInput,
  ): Observable<{ credential: TaskCredential }> {
    return this.http.post<{ credential: TaskCredential }>(
      `${this.baseUrl}/websites/${id}/credentials`,
      payload,
      quietly(),
    );
  }

  /** Try a code source without saving it; `website_id` lets an empty SSH secret mean the saved one. */
  checkCodeSource(payload: {
    website_id?: number;
    local_code?: LocalCodeInput;
    ssh?: SshInput;
  }): Observable<{ ok: boolean; message: string; entries: string[] }> {
    return this.http.post<{ ok: boolean; message: string; entries: string[] }>(
      `${this.baseUrl}/code-source/check`,
      payload,
      quietly(),
    );
  }





  deleteTask(id: number): Observable<{ ok: boolean; deleted_id: number }> {
    return this.http.delete<{ ok: boolean; deleted_id: number }>(`${this.baseUrl}/tasks/${id}`);
  }

  startTask(id: number): Observable<{ ok: boolean }> {
    return this.http.post<{ ok: boolean }>(`${this.baseUrl}/tasks/${id}/start`, {});
  }

  pauseTask(id: number): Observable<{ ok: boolean }> {
    return this.http.post<{ ok: boolean }>(`${this.baseUrl}/tasks/${id}/pause`, {});
  }

  /** Ends the search; what was found is still verified. */
  finishTask(id: number): Observable<unknown> {
    return this.http.post(`${this.baseUrl}/tasks/${id}/finish`, {});
  }

  pauseFixes(id: number): Observable<unknown> {
    return this.http.post(`${this.baseUrl}/tasks/${id}/fixes/pause`, {});
  }

  resumeFixes(id: number): Observable<unknown> {
    return this.http.post(`${this.baseUrl}/tasks/${id}/fixes/resume`, {});
  }


  getTaskGraph(id: number): Observable<{
    nodes: ExplorationNode[];
    edges: { src_id: number; dst_id: number; rel: string }[];
    overview: unknown;
  }> {
    return this.http.get<{
      nodes: ExplorationNode[];
      edges: { src_id: number; dst_id: number; rel: string }[];
      overview: unknown;
    }>(`${this.baseUrl}/tasks/${id}/graph`, quietly());
  }

  getTaskActivity(id: number): Observable<{ activity: ActivityRecord[]; total?: number }> {
    return this.http.get<{ activity: ActivityRecord[]; total?: number }>(
      `${this.baseUrl}/tasks/${id}/activity`,
      quietly(),
    );
  }

  getStaticLeads(id: number): Observable<StaticLeadsResponse> {
    return this.http.get<StaticLeadsResponse>(`${this.baseUrl}/tasks/${id}/static-leads`, quietly());
  }

  addHint(id: number, text: string): Observable<unknown> {
    return this.http.post(`${this.baseUrl}/tasks/${id}/hint`, { text });
  }

  reportUrl(id: number, format: 'md' | 'csv' | 'json'): string {
    return `${this.baseUrl}/tasks/${id}/report?format=${format}`;
  }

  // Test accounts


  deleteCredential(credId: number): Observable<{ ok: boolean }> {
    return this.http.delete<{ ok: boolean }>(`${this.baseUrl}/credentials/${credId}`);
  }

  runIdentityDiff(
    taskId: number,
    payload: { url: string; method: string; body: string },
  ): Observable<IdentityDiffResult> {
    return this.http.post<IdentityDiffResult>(
      `${this.baseUrl}/tasks/${taskId}/identity-diff`,
      payload,
      quietly(),
    );
  }

  // Live Playwright Browser
  getBrowserState(taskId: number, refresh = false): Observable<BrowserState> {
    const q = refresh ? '?refresh=1' : '';
    return this.http.get<BrowserState>(`${this.baseUrl}/tasks/${taskId}/browser/state${q}`, quietly());
  }

  browserNavigate(taskId: number, url: string): Observable<BrowserState> {
    return this.http.post<BrowserState>(`${this.baseUrl}/tasks/${taskId}/browser/navigate`, { url }, quietly());
  }

  browserTakeover(taskId: number, takeover: boolean): Observable<BrowserState> {
    return this.http.post<BrowserState>(`${this.baseUrl}/tasks/${taskId}/browser/takeover`, { takeover }, quietly());
  }

  browserInteract(
    taskId: number,
    payload: {
      kind: 'click' | 'type' | 'key' | 'scroll' | 'back' | 'forward' | 'reload';
      x?: number;
      y?: number;
      text?: string;
      key?: string;
      delta_y?: number;
    },
  ): Observable<BrowserState> {
    return this.http.post<BrowserState>(
      `${this.baseUrl}/tasks/${taskId}/browser/interact`,
      payload,
      quietly(),
    );
  }

  browserSetHeaded(taskId: number, headed: boolean): Observable<BrowserState> {
    return this.http.post<BrowserState>(`${this.baseUrl}/tasks/${taskId}/browser/headed`, { headed }, quietly());
  }










  // Findings and fixes
  listFindings(taskId?: number): Observable<{ findings: FindingRecord[] }> {
    const q = taskId ? `?task_id=${taskId}` : '';
    return this.http.get<{ findings: FindingRecord[] }>(`${this.baseUrl}/findings${q}`, quietly());
  }

  getComparison(scanId: number): Observable<ScanComparison> {
    return this.http.get<ScanComparison>(`${this.baseUrl}/tasks/${scanId}/comparison`, quietly());
  }

  updateFindingStatus(id: number, status: string): Observable<{ finding: FindingRecord }> {
    return this.http.put<{ finding: FindingRecord }>(`${this.baseUrl}/findings/${id}/status`, {
      status,
    });
  }

  listFindingPatches(findingId: number): Observable<{ patches: FindingPatchRecord[] }> {
    return this.http.get<{ patches: FindingPatchRecord[] }>(
      `${this.baseUrl}/findings/${findingId}/patches`,
      quietly(),
    );
  }

  /** Queues a fix; it appears with the finding when it is ready. */
  askForFix(findingId: number): Observable<{ fix: FixJob | null }> {
    return this.http.post<{ fix: FixJob | null }>(`${this.baseUrl}/findings/${findingId}/fix`, {}, quietly());
  }

  applyPatch(patchId: number): Observable<{ ok: boolean; status: string; backup_path: string }> {
    return this.http.post<{ ok: boolean; status: string; backup_path: string }>(
      `${this.baseUrl}/patches/${patchId}/apply`,
      {},
      quietly(),
    );
  }

  rejectPatch(patchId: number): Observable<{ ok: boolean; status: string }> {
    return this.http.post<{ ok: boolean; status: string }>(
      `${this.baseUrl}/patches/${patchId}/reject`,
      {},
      quietly(),
    );
  }

  /** Starts the test; its result appears with the patch. */
  retestPatch(patchId: number): Observable<{ ok: boolean; retest_state: string }> {
    return this.http.post<{ ok: boolean; retest_state: string }>(
      `${this.baseUrl}/patches/${patchId}/retest`,
      {},
      quietly(),
    );
  }

  rollbackPatch(patchId: number): Observable<{ ok: boolean; status: string }> {
    return this.http.post<{ ok: boolean; status: string }>(
      `${this.baseUrl}/patches/${patchId}/rollback`,
      {},
      quietly(),
    );
  }

  // Playbooks
  listSkills(): Observable<{ skills: SkillRecord[] }> {
    return this.http.get<{ skills: SkillRecord[] }>(`${this.baseUrl}/skills`);
  }

  createSkill(payload: {
    slug: string;
    name: string;
    category: string;
    content: string;
    enabled: boolean;
  }): Observable<{ skill: SkillRecord }> {
    return this.http.post<{ skill: SkillRecord }>(`${this.baseUrl}/skills`, payload, quietly());
  }

  updateSkill(
    id: number,
    payload: { name: string; category: string; content: string; enabled: boolean },
  ): Observable<{ skill: SkillRecord }> {
    return this.http.put<{ skill: SkillRecord }>(`${this.baseUrl}/skills/${id}`, payload);
  }

  deleteSkill(id: number): Observable<{ ok: boolean }> {
    return this.http.delete<{ ok: boolean }>(`${this.baseUrl}/skills/${id}`);
  }

  // Traffic and approvals
  searchTraffic(query: { task_id?: number; host?: string; q?: string }): Observable<{ exchanges: TrafficExchange[] }> {
    const params = Object.fromEntries(Object.entries(query).filter(([, value]) => value));
    return this.http.get<{ exchanges: TrafficExchange[] }>(`${this.baseUrl}/traffic`, { params, ...quietly() });
  }

  getTrafficDetail(
    id: string,
  ): Observable<{ exchange: TrafficExchange; request_body: string; response_body: string }> {
    return this.http.get<{
      exchange: TrafficExchange;
      request_body: string;
      response_body: string;
    }>(`${this.baseUrl}/traffic/${id}`, quietly());
  }

  replayTraffic(id: string): Observable<{ replayed: TrafficExchange }> {
    return this.http.post<{ replayed: TrafficExchange }>(
      `${this.baseUrl}/traffic/${id}/replay`,
      {},
      quietly(),
    );
  }

  listInterceptRules(): Observable<{ rules: InterceptRule[] }> {
    return this.http.get<{ rules: InterceptRule[] }>(`${this.baseUrl}/intercept/rules`);
  }

  createInterceptRule(rule: {
    name: string;
    tool_name: string;
    match_type: string;
    pattern: string;
    action: string;
    priority: number;
  }): Observable<{ rule: InterceptRule }> {
    return this.http.post<{ rule: InterceptRule }>(`${this.baseUrl}/intercept/rules`, rule, quietly());
  }

  listPendingApprovals(query: { task_id?: number; all?: boolean }): Observable<{ pending: PendingApproval[] }> {
    return this.http.get<{ pending: PendingApproval[] }>(`${this.baseUrl}/intercept/pending`, {
      params: query,
      ...quietly(),
    });
  }

  decideApproval(id: number, approved: boolean, note?: string): Observable<{ ok: boolean }> {
    return this.http.post<{ ok: boolean }>(`${this.baseUrl}/intercept/pending/${id}/decide`, {
      approved,
      note,
    });
  }

  // AI services, speed and HTTP lab
  listLlmProfiles(): Observable<{ profiles: LlmProfile[] }> {
    return this.http.get<{ profiles: LlmProfile[] }>(`${this.baseUrl}/llm/profiles`);
  }

  upsertLlmProfile(payload: LlmProfileInput): Observable<{ profile: LlmProfile }> {
    return this.http.post<{ profile: LlmProfile }>(`${this.baseUrl}/llm/profiles`, payload, quietly());
  }

  updateLlmProfile(id: number, payload: LlmProfileInput): Observable<{ profile: LlmProfile }> {
    return this.http.put<{ profile: LlmProfile }>(`${this.baseUrl}/llm/profiles/${id}`, payload, quietly());
  }

  deleteLlmProfile(id: number): Observable<{ ok: boolean; deleted_id: number }> {
    return this.http.delete<{ ok: boolean; deleted_id: number }>(
      `${this.baseUrl}/llm/profiles/${id}`,
    );
  }

  testLlmProfile(id: number): Observable<{ ok: boolean; reply: string }> {
    return this.http.post<{ ok: boolean; reply: string }>(
      `${this.baseUrl}/llm/profiles/${id}/test`,
      {},
      quietly(),
    );
  }

  fetchLlmModels(payload: {
    format: string;
    base_url: string;
    api_key: string;
    profile_name?: string;
  }): Observable<{ models: string[] }> {
    return this.http.post<{ models: string[] }>(`${this.baseUrl}/llm/models`, payload, quietly());
  }

  getEgressProfile(): Observable<{
    profile: { name: string; user_agent?: string | null };
    stats: { host: string; sent: number }[];
  }> {
    return this.http.get<{
      profile: { name: string; user_agent?: string | null };
      stats: { host: string; sent: number }[];
    }>(`${this.baseUrl}/egress/profile`);
  }

  setEgressProfile(name: string, user_agent?: string): Observable<unknown> {
    return this.http.put(`${this.baseUrl}/egress/profile`, { name, user_agent });
  }

  getScanLimit(): Observable<{ limit: number }> {
    return this.http.get<{ limit: number }>(`${this.baseUrl}/scan-limit`);
  }

  setScanLimit(limit: number): Observable<{ limit: number }> {
    return this.http.put<{ limit: number }>(`${this.baseUrl}/scan-limit`, { limit });
  }

  sendRawHttp(payload: {
    method: string;
    url: string;
    headers: { name: string; value: string }[];
    body: string;
    raw_wire?: string;
  }): Observable<{ result: RawHttpResult }> {
    return this.http.post<{ result: RawHttpResult }>(`${this.baseUrl}/wire/raw`, payload, quietly());
  }

  runRaceHttp(payload: {
    single: {
      method: string;
      url: string;
      headers: { name: string; value: string }[];
      body: string;
    };
    count: number;
  }): Observable<{ result: RaceResult }> {
    return this.http.post<{ result: RaceResult }>(`${this.baseUrl}/wire/race`, payload, quietly());
  }

}
