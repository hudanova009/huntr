import { JsonPipe } from '@angular/common';
import { Component, OnInit, computed, inject, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute } from '@angular/router';
import { AptiScanApi, LlmProfile, SkillRecord } from '../../api/aptiscan-api';

type SettingsTab = 'skills' | 'ai' | 'speed' | 'lab';

interface SpeedPreset {
  id: string;
  icon: string;
  title: string;
  rps: string;
  desc: string;
  badge?: string;
}

const SPEED_PRESETS: SpeedPreset[] = [
  { id: 'quiet', icon: '🐢', title: 'Stealth / Quiet', rps: '2 req/detik', desc: 'Sangat sopan & minim suara, cocok untuk produksi/sensitif.' },
  { id: 'balanced', icon: '⚖️', title: 'Balanced', rps: '5 req/detik', desc: 'Seimbang antara kecepatan & keamanan target.', badge: 'Disarankan' },
  { id: 'aggressive', icon: '⚡', title: 'Fast / Aggressive', rps: '20 req/detik', desc: 'Cepat untuk lab lokal atau staging yang kuat.' },
  { id: 'off', icon: '🚀', title: 'Unlimited (Off)', rps: 'Tanpa batas', desc: 'Langsung tanpa rate limiter (khusus target lokal).' },
];

@Component({
  selector: 'app-settings',
  imports: [FormsModule, JsonPipe],
  templateUrl: './settings.html',
})
export class Settings implements OnInit {
  private readonly api = inject(AptiScanApi);
  private readonly route = inject(ActivatedRoute);

  protected readonly activeTab = signal<SettingsTab>('skills');
  protected readonly speedPresets = SPEED_PRESETS;
  protected readonly profiles = signal<LlmProfile[]>([]);
  protected readonly skills = signal<SkillRecord[]>([]);
  protected readonly skillCategoryFilter = signal('all');
  protected readonly editingSkillId = signal<number | null>(null);
  protected readonly noiseProfile = signal('off');
  protected readonly hostStats = signal<{ host: string; sent: number }[]>([]);
  protected readonly availableModels = signal<string[]>([]);
  protected readonly editingId = signal<number | null>(null);
  protected readonly statusMsg = signal('');

  // Custom Skill form
  protected skillSlug = '';
  protected skillName = '';
  protected skillCategory = 'Custom';
  protected skillContent = `# Custom Security Playbook\n\n## Objective\nJelaskan skenario audit spesifik aplikasi Anda.\n\n## Checklist\n1. Endpoint atau alur yang harus diperiksa\n2. Kriteria bukti terverifikasi`;
  protected skillEnabled = true;

  protected readonly skillCategories = computed(() => {
    const set = new Set<string>();
    for (const s of this.skills()) {
      if (s.category) set.add(s.category);
    }
    return Array.from(set);
  });

  protected readonly filteredSkills = computed(() => {
    const cat = this.skillCategoryFilter();
    if (cat === 'all') return this.skills();
    return this.skills().filter((s) => s.category === cat);
  });

  protected readonly activeSkillsCount = computed(
    () => this.skills().filter((s) => s.enabled).length,
  );

  // LLM form
  protected selectedProviderCard = 'groq';
  protected name = 'groq-free';
  protected format = 'openai';
  protected baseUrl = 'https://api.groq.com/openai/v1';
  protected model = 'openai/gpt-oss-120b';
  protected apiKey = '';
  protected priority = 100;
  protected isDefault = true;

  // Egress form
  protected selectedNoise = 'balanced';
  protected customUa = '';

  // Pro Lab (Wire & Race)
  protected wireMethod = 'GET';
  protected wireUrl = 'http://example.com/';
  protected wireHeaders = 'User-Agent: AptiScan-WireLab/0.2';
  protected wireBody = '';
  protected rawWire = '';
  protected raceCount = 5;
  protected labLoading = signal(false);
  protected labResult = signal<unknown>(null);
  protected labError = signal('');

  ngOnInit(): void {
    const qTab = this.route.snapshot.queryParamMap.get('tab');
    if (qTab === 'skills' || qTab === 'ai' || qTab === 'speed' || qTab === 'lab') {
      this.activeTab.set(qTab);
    }
    this.load();
  }

  protected load(): void {
    this.api.listSkills().subscribe({ next: (r) => this.skills.set(r.skills) });
    this.api.listLlmProfiles().subscribe({ next: (r) => this.profiles.set(r.profiles) });
    this.api.getEgressProfile().subscribe({
      next: (r) => {
        this.noiseProfile.set(r.profile.name);
        this.selectedNoise = r.profile.name;
        this.hostStats.set(r.stats);
      },
    });
  }

  // ===== SKILLS MANAGER =====
  protected editSkill(s: SkillRecord): void {
    this.editingSkillId.set(s.id);
    this.skillSlug = s.slug;
    this.skillName = s.name;
    this.skillCategory = s.category;
    this.skillContent = s.content;
    this.skillEnabled = s.enabled;
    this.statusMsg.set(`Mengedit skill '${s.name}' (${s.slug}).`);
  }

  protected cancelSkillEdit(): void {
    this.editingSkillId.set(null);
    this.skillSlug = '';
    this.skillName = '';
    this.skillCategory = 'Custom';
    this.skillContent = `# Custom Security Playbook\n\n## Objective\nJelaskan skenario audit spesifik aplikasi Anda.\n\n## Checklist\n1. Endpoint atau alur yang harus diperiksa\n2. Kriteria bukti terverifikasi`;
    this.skillEnabled = true;
    this.statusMsg.set('');
  }

  protected saveSkill(): void {
    if (!this.skillName.trim() || !this.skillContent.trim()) return;
    const editId = this.editingSkillId();
    if (editId !== null) {
      this.api
        .updateSkill(editId, {
          name: this.skillName.trim(),
          category: this.skillCategory,
          content: this.skillContent,
          enabled: this.skillEnabled,
        })
        .subscribe({
          next: () => {
            this.statusMsg.set(`✓ Skill '${this.skillName}' diperbarui.`);
            this.cancelSkillEdit();
            this.load();
          },
          error: (e) => this.statusMsg.set(e?.error?.error ?? 'Gagal update skill'),
        });
      return;
    }

    const slug =
      this.skillSlug.trim() ||
      this.skillName
        .trim()
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, '-')
        .replace(/^-|-$/g, '');

    this.api
      .createSkill({
        slug,
        name: this.skillName.trim(),
        category: this.skillCategory,
        content: this.skillContent,
        enabled: this.skillEnabled,
      })
      .subscribe({
        next: (r) => {
          this.statusMsg.set(`✓ Custom Skill '${r.skill.name}' ditambahkan dan siap dipakai AI!`);
          this.cancelSkillEdit();
          this.load();
        },
        error: (e) => this.statusMsg.set(e?.error?.error ?? 'Gagal menambahkan skill'),
      });
  }

  protected toggleSkill(s: SkillRecord): void {
    this.api
      .updateSkill(s.id, {
        name: s.name,
        category: s.category,
        content: s.content,
        enabled: !s.enabled,
      })
      .subscribe({
        next: () => {
          this.statusMsg.set(
            `Skill '${s.name}' ${!s.enabled ? 'diaktifkan' : 'dinonaktifkan'}.`,
          );
          this.load();
        },
      });
  }

  protected deleteSkill(s: SkillRecord): void {
    if (!confirm(`Hapus skill '${s.name}' (${s.slug})?`)) return;
    this.api.deleteSkill(s.id).subscribe({
      next: () => {
        if (this.editingSkillId() === s.id) this.cancelSkillEdit();
        this.statusMsg.set(`Skill '${s.name}' dihapus.`);
        this.load();
      },
      error: (e) => this.statusMsg.set(e?.error?.error ?? 'Gagal menghapus skill'),
    });
  }

  // ===== AI ENGINE =====
  protected onFormatChange(): void {
    if (this.format === 'anthropic') {
      this.baseUrl = 'https://api.anthropic.com';
      this.model = 'claude-sonnet-4-20250514';
    } else if (this.format === 'ollama') {
      this.baseUrl = 'http://127.0.0.1:11434/v1';
      this.model = 'gemma4:e2b-it-qat';
      this.apiKey = '';
    } else {
      this.baseUrl = 'https://api.openai.com/v1';
      this.model = 'gpt-4o';
    }
  }

  protected applyPreset(preset: 'groq' | 'gemini' | 'openrouter' | 'ollama'): void {
    this.selectedProviderCard = preset;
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
      this.model = 'gemma4:e2b-it-qat';
      this.apiKey = '';
    }
    // When adding a NEW profile, keep the name unique so a second profile of
    // the same provider (for failover) does not overwrite the first.
    if (this.editingId() === null) {
      this.name = this.uniqueProfileName(this.name);
    }
    this.availableModels.set([]);
  }

  /** Returns `base` if unused, else `base-2`, `base-3`, … among existing profiles. */
  private uniqueProfileName(base: string): string {
    const taken = new Set(this.profiles().map((p) => p.name));
    if (!taken.has(base)) return base;
    let n = 2;
    while (taken.has(`${base}-${n}`)) n++;
    return `${base}-${n}`;
  }

  protected fetchModels(): void {
    this.statusMsg.set('Mengambil daftar model aktif dari provider…');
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
            const preferred = r.models.find(
              (m) =>
                m.includes('gpt-oss-120b') ||
                m.includes('llama-3.3') ||
                m.includes('gemini-2.5-flash') ||
                m.includes('qwen'),
            );
            this.model = preferred ?? r.models[0];
          }
          this.statusMsg.set(`Berhasil memuat ${r.models.length} model aktif.`);
        },
        error: (e) =>
          this.statusMsg.set(`Gagal memuat model: ${e?.error?.error ?? e.message}`),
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
    this.statusMsg.set(`Mengedit profil '${p.name}' (#${p.id}). Kosongkan API Key untuk mempertahankan key lama.`);
  }

  protected cancelEdit(): void {
    this.editingId.set(null);
    this.applyPreset('groq');
    this.apiKey = '';
    this.priority = 100;
    this.isDefault = true;
    this.statusMsg.set('');
  }

  protected deleteProfile(p: LlmProfile): void {
    if (!confirm(`Hapus profil AI '${p.name}'?`)) return;
    this.api.deleteLlmProfile(p.id).subscribe({
      next: () => {
        if (this.editingId() === p.id) this.cancelEdit();
        this.statusMsg.set(`Profil '${p.name}' dihapus.`);
        this.load();
      },
      error: (e) => this.statusMsg.set(e?.error?.error ?? 'Gagal menghapus profil'),
    });
  }

  protected saveLlm(): void {
    const editId = this.editingId();
    // For a NEW profile, never reuse an existing name — that would overwrite
    // the other profile instead of adding one. Auto-suffix and tell the user.
    let finalName = this.name.trim();
    if (editId === null) {
      const unique = this.uniqueProfileName(finalName);
      if (unique !== finalName) {
        this.statusMsg.set(`Nama '${finalName}' sudah dipakai — disimpan sebagai '${unique}'.`);
        finalName = unique;
        this.name = unique;
      }
    }
    const payload = {
      name: finalName,
      format: this.format,
      base_url: this.baseUrl.trim(),
      model: this.model.trim(),
      api_key: this.apiKey.trim(),
      priority: this.priority,
      is_default: this.isDefault,
    };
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
            ? 'Profil AI diperbarui (API Key terenkripsi AES-256-GCM).'
            : 'Profil AI disimpan (API Key terenkripsi AES-256-GCM).',
        );
        this.load();
      },
      error: (e) => this.statusMsg.set(e?.error?.error ?? 'Gagal menyimpan profil AI'),
    });
  }

  protected testProfile(p: LlmProfile): void {
    this.statusMsg.set(`Menguji koneksi ${p.name}…`);
    this.api.testLlmProfile(p.id).subscribe({
      next: (r) => this.statusMsg.set(`✓ ${p.name} aktif! Balasan: ${r.reply}`),
      error: (e) => this.statusMsg.set(`✕ Tes gagal: ${e?.error?.error ?? e.message}`),
    });
  }

  // ===== SPEED & LAB =====
  protected applySpeed(id: string): void {
    this.selectedNoise = id;
    this.api.setEgressProfile(id, this.customUa.trim() || undefined).subscribe(() => {
      this.statusMsg.set(`Kecepatan scan diatur ke '${id}'.`);
      this.load();
    });
  }

  private parseWireHeaders(): { name: string; value: string }[] {
    return this.wireHeaders
      .split('\n')
      .map((l) => l.trim())
      .filter((l) => l.includes(':'))
      .map((l) => {
        const idx = l.indexOf(':');
        return { name: l.slice(0, idx).trim(), value: l.slice(idx + 1).trim() };
      });
  }

  protected sendRaw(): void {
    this.labLoading.set(true);
    this.labError.set('');
    this.api
      .sendRawHttp({
        method: this.wireMethod,
        url: this.wireUrl,
        headers: this.parseWireHeaders(),
        body: this.wireBody,
        raw_wire: this.rawWire.trim() ? this.rawWire : undefined,
      })
      .subscribe({
        next: (r) => {
          this.labResult.set(r);
          this.labLoading.set(false);
        },
        error: (e) => {
          this.labError.set(e?.error?.error ?? 'Raw HTTP gagal');
          this.labLoading.set(false);
        },
      });
  }

  protected sendRace(): void {
    this.labLoading.set(true);
    this.labError.set('');
    this.api
      .runRaceHttp({
        single: {
          method: this.wireMethod,
          url: this.wireUrl,
          headers: this.parseWireHeaders(),
          body: this.wireBody,
        },
        count: this.raceCount,
      })
      .subscribe({
        next: (r) => {
          this.labResult.set(r);
          this.labLoading.set(false);
        },
        error: (e) => {
          this.labError.set(e?.error?.error ?? 'Race HTTP gagal');
          this.labLoading.set(false);
        },
      });
  }
}
