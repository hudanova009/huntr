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
  /** Fixes of this scan now in the project files; undo needs the scan to exist. */
  applied_patches?: number;
  pending_approvals?: number;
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
  summary: string;
  poc: string;
  measured_impact: string;
  remediation: string;
  finding_type?: string;
  /** Browser checks, only when asked for one scan. */
  verifications?: Pick<FindingVerification, 'outcome' | 'role_label' | 'notes' | 'evidence_url'>[];
  created_at: string;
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
  retest_result: string;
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

export interface EngineEvent {
  exploration_id: number;
  kind: string;
  worker: string;
  summary: string;
  ts: string;
}

@Injectable({ providedIn: 'root' })
export class HavenApi {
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

  listTasks(): Observable<{ tasks: TaskRecord[] }> {
    return this.http.get<{ tasks: TaskRecord[] }>(`${this.baseUrl}/tasks`);
  }

  createTask(payload: {
    title: string;
    description: string;
    goal: string;
    scope: { kind: string; value: string }[];
    target_gate: boolean;
    turbo_mode: boolean;
    llm_rotate: boolean;
    auto_start: boolean;
  }): Observable<{ task: TaskRecord }> {
    return this.http.post<{ task: TaskRecord }>(`${this.baseUrl}/tasks`, payload);
  }

  getTask(id: number): Observable<{
    task: TaskRecord;
    progress: TaskProgress;
    scope: { id: number; kind: string; value: string; approved: boolean }[];
    credentials: TaskCredential[];
    ssh: SshTargetConfig | null;
    verifications: FindingVerification[];
  }> {
    return this.http.get<{
      task: TaskRecord;
      progress: TaskProgress;
      scope: { id: number; kind: string; value: string; approved: boolean }[];
      credentials: TaskCredential[];
      ssh: SshTargetConfig | null;
      verifications: FindingVerification[];
    }>(`${this.baseUrl}/tasks/${id}`);
  }

  updateTask(
    id: number,
    payload: {
      title: string;
      description: string;
      goal: string;
      scope: { kind: string; value: string }[];
      target_gate: boolean;
      turbo_mode: boolean;
      llm_rotate: boolean;
    },
  ): Observable<{ task: TaskRecord }> {
    return this.http.put<{ task: TaskRecord }>(`${this.baseUrl}/tasks/${id}`, payload);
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

  updateTaskFlags(
    id: number,
    flags: { target_gate?: boolean; turbo_mode?: boolean; llm_rotate?: boolean },
  ): Observable<{ task: TaskRecord }> {
    return this.http.put<{ task: TaskRecord }>(`${this.baseUrl}/tasks/${id}/flags`, flags);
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

  addHint(id: number, text: string): Observable<unknown> {
    return this.http.post(`${this.baseUrl}/tasks/${id}/hint`, { text });
  }

  reportUrl(id: number, format: 'md' | 'csv' | 'json'): string {
    return `${this.baseUrl}/tasks/${id}/report?format=${format}`;
  }

  // Credentials & Identity Diff
  listCredentials(taskId: number): Observable<{ credentials: TaskCredential[] }> {
    return this.http.get<{ credentials: TaskCredential[] }>(
      `${this.baseUrl}/tasks/${taskId}/credentials`,
    );
  }

  addCredential(
    taskId: number,
    payload: {
      role_label: string;
      username: string;
      password: string;
      login_url: string;
      auth_header: string;
      cookies: string;
      notes: string;
    },
  ): Observable<{ credential: TaskCredential }> {
    return this.http.post<{ credential: TaskCredential }>(
      `${this.baseUrl}/tasks/${taskId}/credentials`,
      payload,
    );
  }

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

  // Dev Server SSH
  getSshConfig(taskId: number): Observable<{ ssh: SshTargetConfig | null }> {
    return this.http.get<{ ssh: SshTargetConfig | null }>(`${this.baseUrl}/tasks/${taskId}/ssh`);
  }

  saveSshConfig(
    taskId: number,
    payload: {
      host: string;
      port: number;
      username: string;
      auth_type: string;
      secret: string;
      app_root_path: string;
      auto_git_branch: boolean;
    },
  ): Observable<{ ssh: SshTargetConfig }> {
    return this.http.put<{ ssh: SshTargetConfig }>(
      `${this.baseUrl}/tasks/${taskId}/ssh`,
      payload,
    );
  }

  testSshConfig(taskId: number): Observable<{ ok: boolean; message: string }> {
    return this.http.post<{ ok: boolean; message: string }>(
      `${this.baseUrl}/tasks/${taskId}/ssh/test`,
      {},
    );
  }

  deleteSshConfig(taskId: number): Observable<{ ok: boolean }> {
    return this.http.delete<{ ok: boolean }>(`${this.baseUrl}/tasks/${taskId}/ssh`);
  }

  // Local Code Folder (standalone remediation target)
  getLocalCode(taskId: number): Observable<{ local_code: LocalCodeConfig | null }> {
    return this.http.get<{ local_code: LocalCodeConfig | null }>(
      `${this.baseUrl}/tasks/${taskId}/local-code`,
    );
  }

  saveLocalCode(
    taskId: number,
    payload: { app_root_path: string; auto_git_branch: boolean },
  ): Observable<{ local_code: LocalCodeConfig }> {
    return this.http.put<{ local_code: LocalCodeConfig }>(
      `${this.baseUrl}/tasks/${taskId}/local-code`,
      payload,
    );
  }

  validateLocalCode(
    taskId: number,
    app_root_path: string,
  ): Observable<{ ok: boolean; root: string; entries: string[] }> {
    return this.http.post<{ ok: boolean; root: string; entries: string[] }>(
      `${this.baseUrl}/tasks/${taskId}/local-code/validate`,
      { app_root_path },
    );
  }

  deleteLocalCode(taskId: number): Observable<{ ok: boolean }> {
    return this.http.delete<{ ok: boolean }>(`${this.baseUrl}/tasks/${taskId}/local-code`);
  }

  getCodeSource(taskId: number): Observable<{ configured: boolean; kind: string; root: string }> {
    return this.http.get<{ configured: boolean; kind: string; root: string }>(
      `${this.baseUrl}/tasks/${taskId}/code-source`,
    );
  }

  // Findings & GitLab-Style Code Patches
  listFindings(taskId?: number): Observable<{ findings: FindingRecord[] }> {
    const q = taskId ? `?task_id=${taskId}` : '';
    return this.http.get<{ findings: FindingRecord[] }>(`${this.baseUrl}/findings${q}`, quietly());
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

  generateFindingPatch(findingId: number): Observable<{ patch: FindingPatchRecord }> {
    return this.http.post<{ patch: FindingPatchRecord }>(
      `${this.baseUrl}/findings/${findingId}/generate-patch`,
      {},
      quietly(),
    );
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

  retestPatch(patchId: number): Observable<{ ok: boolean; retest_result: string }> {
    return this.http.post<{ ok: boolean; retest_result: string }>(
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

  // Skills / Playbooks Manager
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
    return this.http.post<{ skill: SkillRecord }>(`${this.baseUrl}/skills`, payload);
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

  // Traffic & Intercept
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
    return this.http.post<{ rule: InterceptRule }>(`${this.baseUrl}/intercept/rules`, rule);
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

  // LLM & Egress & Wire Lab
  listLlmProfiles(): Observable<{ profiles: LlmProfile[] }> {
    return this.http.get<{ profiles: LlmProfile[] }>(`${this.baseUrl}/llm/profiles`);
  }

  upsertLlmProfile(payload: {
    name: string;
    format: string;
    base_url: string;
    model: string;
    api_key: string;
    priority: number;
    is_default: boolean;
  }): Observable<{ profile: LlmProfile }> {
    return this.http.post<{ profile: LlmProfile }>(`${this.baseUrl}/llm/profiles`, payload);
  }

  updateLlmProfile(
    id: number,
    payload: {
      name: string;
      format: string;
      base_url: string;
      model: string;
      api_key: string;
      priority: number;
      is_default: boolean;
    },
  ): Observable<{ profile: LlmProfile }> {
    return this.http.put<{ profile: LlmProfile }>(`${this.baseUrl}/llm/profiles/${id}`, payload);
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
    );
  }

  fetchLlmModels(payload: {
    format: string;
    base_url: string;
    api_key: string;
    profile_name?: string;
  }): Observable<{ models: string[] }> {
    return this.http.post<{ models: string[] }>(`${this.baseUrl}/llm/models`, payload);
  }

  getEgressProfile(): Observable<{
    profile: { name: string; rps: number; burst: number };
    stats: { host: string; sent: number }[];
  }> {
    return this.http.get<{
      profile: { name: string; rps: number; burst: number };
      stats: { host: string; sent: number }[];
    }>(`${this.baseUrl}/egress/profile`);
  }

  setEgressProfile(name: string, user_agent?: string): Observable<unknown> {
    return this.http.put(`${this.baseUrl}/egress/profile`, { name, user_agent });
  }

  sendRawHttp(payload: {
    method: string;
    url: string;
    headers: { name: string; value: string }[];
    body: string;
    raw_wire?: string;
  }): Observable<unknown> {
    return this.http.post(`${this.baseUrl}/wire/raw`, payload);
  }

  runRaceHttp(payload: {
    single: {
      method: string;
      url: string;
      headers: { name: string; value: string }[];
      body: string;
    };
    count: number;
  }): Observable<unknown> {
    return this.http.post(`${this.baseUrl}/wire/race`, payload);
  }

  eventsUrl(): string {
    return `${this.baseUrl}/events`;
  }
}
