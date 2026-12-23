import { HttpClient } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';
import { Observable } from 'rxjs';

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

export interface TaskRecord {
  id: number;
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
  created_at: string;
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
export class AptiScanApi {
  private readonly http = inject(HttpClient);
  private readonly baseUrl =
    typeof window !== 'undefined' && window.location.port === '4200'
      ? 'http://127.0.0.1:8787/api'
      : '/api';

  health(): Observable<HealthResponse> {
    return this.http.get<HealthResponse>(`${this.baseUrl}/health`);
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

  getTaskGraph(
    id: number,
  ): Observable<{ nodes: ExplorationNode[]; edges: { src_id: number; dst_id: number; rel: string }[]; overview: unknown }> {
    return this.http.get<{
      nodes: ExplorationNode[];
      edges: { src_id: number; dst_id: number; rel: string }[];
      overview: unknown;
    }>(`${this.baseUrl}/tasks/${id}/graph`);
  }

  getTaskActivity(id: number): Observable<{ activity: ActivityRecord[] }> {
    return this.http.get<{ activity: ActivityRecord[] }>(`${this.baseUrl}/tasks/${id}/activity`);
  }

  addHint(id: number, text: string): Observable<unknown> {
    return this.http.post(`${this.baseUrl}/tasks/${id}/hint`, { text });
  }

  reportUrl(id: number, format: 'md' | 'csv' | 'json'): string {
    return `${this.baseUrl}/tasks/${id}/report?format=${format}`;
  }

  listFindings(taskId?: number): Observable<{ findings: FindingRecord[] }> {
    const q = taskId ? `?task_id=${taskId}` : '';
    return this.http.get<{ findings: FindingRecord[] }>(`${this.baseUrl}/findings${q}`);
  }

  updateFindingStatus(id: number, status: string): Observable<{ finding: FindingRecord }> {
    return this.http.put<{ finding: FindingRecord }>(`${this.baseUrl}/findings/${id}/status`, {
      status,
    });
  }

  searchTraffic(host?: string, q?: string): Observable<{ exchanges: TrafficExchange[] }> {
    const params = new URLSearchParams();
    if (host) params.set('host', host);
    if (q) params.set('q', q);
    const suffix = params.toString() ? `?${params.toString()}` : '';
    return this.http.get<{ exchanges: TrafficExchange[] }>(`${this.baseUrl}/traffic${suffix}`);
  }

  getTrafficDetail(
    id: string,
  ): Observable<{ exchange: TrafficExchange; request_body: string; response_body: string }> {
    return this.http.get<{
      exchange: TrafficExchange;
      request_body: string;
      response_body: string;
    }>(`${this.baseUrl}/traffic/${id}`);
  }

  replayTraffic(id: string): Observable<{ replayed: TrafficExchange }> {
    return this.http.post<{ replayed: TrafficExchange }>(`${this.baseUrl}/traffic/${id}/replay`, {});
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

  listPendingApprovals(all = false): Observable<{ pending: PendingApproval[] }> {
    return this.http.get<{ pending: PendingApproval[] }>(
      `${this.baseUrl}/intercept/pending?all=${all}`,
    );
  }

  decideApproval(id: number, approved: boolean, note?: string): Observable<{ ok: boolean }> {
    return this.http.post<{ ok: boolean }>(`${this.baseUrl}/intercept/pending/${id}/decide`, {
      approved,
      note,
    });
  }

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

  getEgressProfile(): Observable<{ profile: { name: string; rps: number; burst: number }; stats: { host: string; sent: number }[] }> {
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
    single: { method: string; url: string; headers: { name: string; value: string }[]; body: string };
    count: number;
  }): Observable<unknown> {
    return this.http.post(`${this.baseUrl}/wire/race`, payload);
  }

  eventsUrl(): string {
    return `${this.baseUrl}/events`;
  }
}
