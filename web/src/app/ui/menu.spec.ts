import { Component, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { Menu } from './menu';

@Component({
  imports: [Menu],
  template: `<app-menu label="Pilihan"><button type="button" (click)="picked.set(true)">Hapus</button></app-menu>
    <p>luar</p>`,
})
class Host {
  readonly picked = signal(false);
}

describe('Menu', () => {
  async function open() {
    const fixture = TestBed.createComponent(Host);
    await fixture.whenStable();
    const el = fixture.nativeElement as HTMLElement;
    const trigger = el.querySelector<HTMLButtonElement>('.menu-trigger')!;
    expect(el.textContent).not.toContain('Hapus');
    trigger.click();
    await fixture.whenStable();
    expect([el.textContent?.includes('Hapus'), trigger.getAttribute('aria-expanded')]).toEqual([true, 'true']);
    return { fixture, el, trigger };
  }

  it('closes after choosing', async () => {
    const { fixture, el } = await open();
    el.querySelector<HTMLButtonElement>('.menu-list button')!.click();
    await fixture.whenStable();
    expect([fixture.componentInstance.picked(), el.querySelector('.menu-list')]).toEqual([true, null]);
  });

  it('closes with Escape and gives the focus back', async () => {
    const { fixture, el, trigger } = await open();
    document.body.append(el);
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
    await fixture.whenStable();
    expect([el.querySelector('.menu-list'), document.activeElement]).toEqual([null, trigger]);
    el.remove();
  });

  it('closes when clicking elsewhere', async () => {
    const { fixture, el } = await open();
    document.body.append(el);
    el.querySelector('p')!.click();
    await fixture.whenStable();
    expect(el.querySelector('.menu-list')).toBeNull();
    el.remove();
  });
});
