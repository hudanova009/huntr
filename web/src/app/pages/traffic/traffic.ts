import { Component, OnInit, inject, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { AptiScanApi, TrafficExchange } from '../../api/aptiscan-api';

@Component({
  selector: 'app-traffic',
  imports: [FormsModule],
  templateUrl: './traffic.html',
})
export class Traffic implements OnInit {
  private readonly api = inject(AptiScanApi);
  protected readonly exchanges = signal<TrafficExchange[]>([]);
  protected readonly selected = signal<{
    exchange: TrafficExchange;
    request_body: string;
    response_body: string;
  } | null>(null);
  protected hostFilter = '';
  protected queryFilter = '';
  protected replayMsg = signal('');

  ngOnInit(): void {
    this.search();
  }

  protected search(): void {
    this.api.searchTraffic(this.hostFilter.trim(), this.queryFilter.trim()).subscribe({
      next: (res) => this.exchanges.set(res.exchanges),
    });
  }

  protected inspect(ex: TrafficExchange): void {
    this.api.getTrafficDetail(ex.id).subscribe({
      next: (d) => this.selected.set(d),
    });
  }

  protected replay(id: string): void {
    this.replayMsg.set('Replaying…');
    this.api.replayTraffic(id).subscribe({
      next: (res) => {
        this.replayMsg.set(`Replayed → HTTP ${res.replayed.status_code} (${res.replayed.duration_ms}ms)`);
        this.search();
      },
      error: (err) => this.replayMsg.set(err?.error?.error ?? 'Replay failed'),
    });
  }
}
