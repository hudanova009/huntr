import { ChangeDetectionStrategy, Component, input } from '@angular/core';

/** A page without content yet: picture, what it means, and the next step inside. */
@Component({
  selector: 'app-empty',
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <svg viewBox="0 0 240 150" fill="none" aria-hidden="true">
      <defs>
        <linearGradient id="huntr-empty" x1="0" y1="0" x2="1" y2="1">
          <stop stop-color="#6366f1" />
          <stop offset="1" stop-color="#06b6d4" />
        </linearGradient>
      </defs>
      <ellipse cx="120" cy="138" rx="86" ry="7" fill="currentColor" opacity=".07" />
      <g class="float">
        <rect x="38" y="16" width="164" height="108" rx="12" fill="var(--panel)" stroke="var(--border)" stroke-width="2" />
        <path d="M38 40h164" stroke="var(--border)" stroke-width="2" />
        <circle cx="52" cy="28" r="3" fill="#f87171" />
        <circle cx="62" cy="28" r="3" fill="#fbbf24" />
        <circle cx="72" cy="28" r="3" fill="#4ade80" />
        <rect x="86" y="23" width="102" height="10" rx="5" fill="currentColor" opacity=".08" />
        <g fill="currentColor" opacity=".08">
          <rect x="52" y="54" width="58" height="8" rx="4" />
          <rect x="52" y="70" width="42" height="8" rx="4" />
          <rect x="52" y="94" width="50" height="16" rx="6" />
        </g>
      </g>
      @switch (kind()) {
        @case ('website') {
          <circle cx="158" cy="92" r="27" fill="url(#huntr-empty)" />
          <path d="M158 80v24M146 92h24" stroke="#fff" stroke-width="4" stroke-linecap="round" />
        }
        @case ('scan') {
          <circle cx="152" cy="84" r="25" fill="var(--panel)" stroke="url(#huntr-empty)" stroke-width="7" />
          <path d="m171 103 19 19" stroke="url(#huntr-empty)" stroke-width="10" stroke-linecap="round" />
          <path class="sweep" d="M152 84V66a18 18 0 0 1 16 10z" fill="#06b6d4" opacity=".55" />
        }
        @default {
          <path d="M158 58l-28 12v18c0 16 10 29 28 36 18-7 28-20 28-36V70z" fill="url(#huntr-empty)" />
          <path d="m146 91 9 9 16-18" stroke="#fff" stroke-width="5" stroke-linecap="round" stroke-linejoin="round" />
        }
      }
    </svg>
    <h2>{{ title() }}</h2>
    <p>{{ text() }}</p>
    <div class="row"><ng-content /></div>
  `,
  styles: `
    :host {
      display: flex;
      flex-direction: column;
      align-items: center;
      padding: 3.2rem 1.5rem 3.6rem;
      text-align: center;
    }
    svg {
      width: min(280px, 70vw);
      color: var(--text-strong);
    }
    h2 {
      margin: 1.3rem 0 0.4rem;
      font-size: 1.3rem;
      letter-spacing: -0.02em;
    }
    p {
      max-width: 46ch;
      margin: 0 0 1.4rem;
      color: var(--muted);
      font-size: 0.93rem;
      line-height: 1.6;
    }
    .row {
      justify-content: center;
    }
    .sweep {
      transform-origin: 152px 84px;
      animation: sweep 4s linear infinite;
    }
    @keyframes sweep {
      to {
        transform: rotate(360deg);
      }
    }
  `,
})
export class Empty {
  readonly kind = input<'website' | 'scan' | 'clear'>('clear');
  readonly title = input.required<string>();
  readonly text = input('');
}
