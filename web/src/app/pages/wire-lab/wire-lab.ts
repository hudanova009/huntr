import { JsonPipe } from '@angular/common';
import { Component, inject, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { AptiScanApi } from '../../api/aptiscan-api';

@Component({
  selector: 'app-wire-lab',
  imports: [FormsModule, JsonPipe],
  templateUrl: './wire-lab.html',
})
export class WireLab {
  private readonly api = inject(AptiScanApi);
  protected method = 'GET';
  protected url = 'http://example.com/';
  protected headersText = 'User-Agent: AptiScan-WireLab/0.1';
  protected body = '';
  protected rawWire = '';
  protected raceCount = 5;

  protected loading = signal(false);
  protected result = signal<unknown>(null);
  protected error = signal('');

  private parseHeaders(): { name: string; value: string }[] {
    return this.headersText
      .split('\n')
      .map((l) => l.trim())
      .filter((l) => l.includes(':'))
      .map((l) => {
        const idx = l.indexOf(':');
        return { name: l.slice(0, idx).trim(), value: l.slice(idx + 1).trim() };
      });
  }

  protected sendRaw(): void {
    this.loading.set(true);
    this.error.set('');
    this.api
      .sendRawHttp({
        method: this.method,
        url: this.url,
        headers: this.parseHeaders(),
        body: this.body,
        raw_wire: this.rawWire.trim() ? this.rawWire : undefined,
      })
      .subscribe({
        next: (r) => {
          this.result.set(r);
          this.loading.set(false);
        },
        error: (e) => {
          this.error.set(e?.error?.error ?? 'Raw HTTP request failed');
          this.loading.set(false);
        },
      });
  }

  protected sendRace(): void {
    this.loading.set(true);
    this.error.set('');
    this.api
      .runRaceHttp({
        single: {
          method: this.method,
          url: this.url,
          headers: this.parseHeaders(),
          body: this.body,
        },
        count: this.raceCount,
      })
      .subscribe({
        next: (r) => {
          this.result.set(r);
          this.loading.set(false);
        },
        error: (e) => {
          this.error.set(e?.error?.error ?? 'Race HTTP burst failed');
          this.loading.set(false);
        },
      });
  }
}
