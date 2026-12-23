import { Component, OnInit, inject, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { AptiScanApi, LlmProfile } from '../../api/aptiscan-api';

@Component({
  selector: 'app-settings',
  imports: [FormsModule],
  templateUrl: './settings.html',
})
export class Settings implements OnInit {
  private readonly api = inject(AptiScanApi);
  protected readonly profiles = signal<LlmProfile[]>([]);
  protected readonly noiseProfile = signal('off');
  protected readonly hostStats = signal<{ host: string; sent: number }[]>([]);
  protected readonly availableModels = signal<string[]>([]);
  protected readonly editingId = signal<number | null>(null);
  protected readonly statusMsg = signal('');

  protected name = 'default-llm';
  protected format = 'openai';
  protected baseUrl = 'https://api.openai.com/v1';
  protected model = 'gpt-4o';
  protected apiKey = '';
  protected priority = 100;
  protected isDefault = true;

  protected selectedNoise = 'off';
  protected customUa = '';

  ngOnInit(): void {
    this.load();
  }

  protected load(): void {
    this.api.listLlmProfiles().subscribe({
      next: (r) => this.profiles.set(r.profiles),
    });
    this.api.getEgressProfile().subscribe({
      next: (r) => {
        this.noiseProfile.set(r.profile.name);
        this.selectedNoise = r.profile.name;
        this.hostStats.set(r.stats);
      },
    });
  }

  protected onFormatChange(): void {
    if (this.format === 'anthropic') {
      this.baseUrl = 'https://api.anthropic.com';
      this.model = 'claude-sonnet-4-20250514';
    } else if (this.format === 'ollama') {
      this.baseUrl = 'http://127.0.0.1:11434/v1';
      this.model = 'qwen2.5-coder:14b';
      this.apiKey = '';
    } else {
      this.baseUrl = 'https://api.openai.com/v1';
      this.model = 'gpt-4o';
    }
  }

  protected applyPreset(preset: 'groq' | 'gemini' | 'openrouter' | 'ollama'): void {
    if (preset === 'groq') {
      this.name = 'groq-free';
      this.format = 'openai';
      this.baseUrl = 'https://api.groq.com/openai/v1';
      this.model = 'openai/gpt-oss-120b';
    } else if (preset === 'gemini') {
      this.name = 'gemini-free';
      this.format = 'openai';
      this.baseUrl = 'https://generativelanguage.googleapis.com/v1beta/openai';
      this.model = 'gemini-2.5-flash';
    } else if (preset === 'openrouter') {
      this.name = 'openrouter-free';
      this.format = 'openai';
      this.baseUrl = 'https://openrouter.ai/api/v1';
      this.model = 'qwen/qwen3-coder:free';
    } else {
      this.name = 'local-ollama';
      this.format = 'ollama';
      this.baseUrl = 'http://127.0.0.1:11434/v1';
      this.model = 'qwen2.5-coder:7b';
      this.apiKey = '';
    }
    this.availableModels.set([]);
  }

  protected fetchModels(): void {
    this.statusMsg.set('Fetching live models from provider…');
    this.api
      .fetchLlmModels({
        format: this.format,
        base_url: this.baseUrl.trim(),
        api_key: this.apiKey.trim(),
        profile_name: this.name.trim(),
      })
      .subscribe({
        next: (r) => {
          this.availableModels.set(r.models);
          if (r.models.length > 0 && !r.models.includes(this.model)) {
            this.model = r.models[0];
          }
          this.statusMsg.set(`Loaded ${r.models.length} live models from provider.`);
        },
        error: (e) =>
          this.statusMsg.set(`Fetch models failed: ${e?.error?.error ?? e.message}`),
      });
  }

  protected editProfile(p: LlmProfile): void {
    this.editingId.set(p.id);
    this.name = p.name;
    this.format = p.format;
    this.baseUrl = p.base_url;
    this.model = p.model;
    this.apiKey = '';
    this.priority = p.priority;
    this.isDefault = p.is_default;
    this.availableModels.set([]);
    this.statusMsg.set(`Editing profile '${p.name}' (#${p.id}). Leave API Key empty to keep existing key.`);
  }

  protected cancelEdit(): void {
    this.editingId.set(null);
    this.name = 'default-llm';
    this.format = 'openai';
    this.baseUrl = 'https://api.openai.com/v1';
    this.model = 'gpt-4o';
    this.apiKey = '';
    this.priority = 100;
    this.isDefault = true;
    this.availableModels.set([]);
    this.statusMsg.set('');
  }

  protected deleteProfile(p: LlmProfile): void {
    if (!confirm(`Delete LLM profile '${p.name}'?`)) return;
    this.api.deleteLlmProfile(p.id).subscribe({
      next: () => {
        if (this.editingId() === p.id) {
          this.cancelEdit();
        }
        this.statusMsg.set(`Deleted profile '${p.name}'.`);
        this.load();
      },
      error: (e) => this.statusMsg.set(e?.error?.error ?? 'Failed to delete LLM profile'),
    });
  }

  protected saveLlm(): void {
    const payload = {
      name: this.name.trim(),
      format: this.format,
      base_url: this.baseUrl.trim(),
      model: this.model.trim(),
      api_key: this.apiKey.trim(),
      priority: this.priority,
      is_default: this.isDefault,
    };
    const editId = this.editingId();
    const req$ =
      editId !== null
        ? this.api.updateLlmProfile(editId, payload)
        : this.api.upsertLlmProfile(payload);

    req$.subscribe({
      next: () => {
        this.apiKey = '';
        const wasEdit = editId !== null;
        this.editingId.set(null);
        this.statusMsg.set(
          wasEdit
            ? 'LLM profile updated (API key sealed with AES-256-GCM).'
            : 'LLM profile saved (API key sealed with AES-256-GCM).',
        );
        this.load();
      },
      error: (e) => this.statusMsg.set(e?.error?.error ?? 'Failed to save LLM profile'),
    });
  }

  protected testProfile(p: LlmProfile): void {
    this.statusMsg.set(`Testing ${p.name}…`);
    this.api.testLlmProfile(p.id).subscribe({
      next: (r) => this.statusMsg.set(`${p.name} responded: ${r.reply}`),
      error: (e) => this.statusMsg.set(`Test failed: ${e?.error?.error ?? e.message}`),
    });
  }

  protected saveNoise(): void {
    this.api
      .setEgressProfile(this.selectedNoise, this.customUa.trim() || undefined)
      .subscribe(() => {
        this.statusMsg.set(`Noise profile updated to '${this.selectedNoise}'.`);
        this.load();
      });
  }
}
